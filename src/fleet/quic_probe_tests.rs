use super::*;
use crate::{fleet::route_strategy::RoutePreference, network::Network};
use rustls::pki_types::PrivatePkcs8KeyDer;
use std::{
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

fn openssl(root: &Path, args: &[&str]) {
    let result = Command::new("openssl")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .expect("OpenSSL fixture generator");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

pub(crate) fn fixture(root: &Path) {
    openssl(
        root,
        &[
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:P-256",
            "-nodes",
            "-keyout",
            "root.key",
            "-out",
            "root.pem",
            "-subj",
            "/CN=ferroc QUIC TEST ONLY",
            "-days",
            "2",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign",
        ],
    );
    openssl(
        root,
        &[
            "x509", "-in", "root.pem", "-outform", "DER", "-out", "root.der",
        ],
    );
    for (name, extension) in [
        (
            "server",
            "extendedKeyUsage=serverAuth,clientAuth\nsubjectAltName=DNS:localhost\n",
        ),
        (
            "client",
            "extendedKeyUsage=serverAuth,clientAuth\nsubjectAltName=DNS:localhost\n",
        ),
        (
            "other",
            "extendedKeyUsage=serverAuth,clientAuth\nsubjectAltName=DNS:localhost\n",
        ),
    ] {
        let key = format!("{name}.key");
        let der = format!("{name}.der");
        let p8 = format!("{name}.pk8");
        let csr = format!("{name}.csr");
        let ext = format!("{name}.ext");
        std::fs::write(root.join(&ext), extension).unwrap();
        openssl(
            root,
            &[
                "req",
                "-new",
                "-newkey",
                "ec",
                "-pkeyopt",
                "ec_paramgen_curve:P-256",
                "-nodes",
                "-subj",
                "/CN=ferroc probe TEST ONLY",
                "-keyout",
                &key,
                "-out",
                &csr,
            ],
        );
        openssl(
            root,
            &[
                "x509",
                "-req",
                "-in",
                &csr,
                "-CA",
                "root.pem",
                "-CAkey",
                "root.key",
                "-CAcreateserial",
                "-days",
                "2",
                "-extfile",
                &ext,
                "-outform",
                "DER",
                "-out",
                &der,
            ],
        );
        openssl(
            root,
            &[
                "pkcs8", "-topk8", "-nocrypt", "-in", &key, "-outform", "DER", "-out", &p8,
            ],
        );
    }
}
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn stock_private_material(root: &Path) {
    use std::io::Write;
    fixture(root);
    // Both roles may become the carrier dialer or listener; direct QUIC needs
    // each stock certificate to remain valid for either TLS authentication role.
    for role in ["client", "server"] {
        let key = std::fs::read(root.join(format!("{role}.pk8"))).unwrap();
        crate::fleet::identity::new_private(&root.join(format!("{role}.private.der")))
            .unwrap()
            .write_all(&key)
            .unwrap();
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn stock_private_db(path: &Path, data: &Path) {
    crate::fleet::identity::make_directory(data).unwrap();
    crate::fleet::identity::make_directory(path.parent().unwrap()).unwrap();
    drop(crate::fleet::identity::new_private(path).unwrap());
}

pub(in crate::fleet) fn trust(root: &Path, local: &str, peer: &str) -> ProbeTrust {
    let read = |p: &str| std::fs::read(root.join(p)).unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(read("root.der"))).unwrap();
    ProbeTrust {
        local_chain: vec![CertificateDer::from(read(&format!("{local}.der")))],
        local_key: PrivatePkcs8KeyDer::from(read(&format!("{local}.pk8"))).into(),
        peer_roots: roots,
        peer_leaf_sha256: Sha256::digest(read(&format!("{peer}.der"))).into(),
    }
}

#[tokio::test]
#[ignore = "needs OpenSSL CLI to generate ephemeral certificates"]
async fn actual_mtls_probe_rejects_wrong_leaf_hostname_and_binding() {
    const CHILD: &str = "FERROC_TEST_AUTO_QUIC";
    if std::env::var_os(CHILD).is_none() {
        let mut child = Command::new(std::env::current_exe().unwrap());
        crate::network::test_without_proxy_env(&mut child);
        let result = child
            .args([
                "fleet::quic_probe::tests::actual_mtls_probe_rejects_wrong_leaf_hostname_and_binding",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("QUIC-PROBE: positive"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        print!("{stdout}");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let local = "127.0.0.1:0".parse().unwrap();
    for (case, client, host, context) in [
        ("positive", "client", "localhost", [7; 32]),
        ("wrong client pin", "other", "localhost", [7; 32]),
        ("wrong server pin", "client", "localhost", [7; 32]),
        ("wrong hostname", "client", "wrong.localhost", [7; 32]),
        ("wrong binding", "client", "localhost", [8; 32]),
    ] {
        let network = Network::default();
        let plan =
            RoutePlan::new(&network, RoutePreference::default(), Duration::from_secs(8)).unwrap();
        let server =
            ProbeListener::bind(&plan, local, trust(dir.path(), "server", "client")).unwrap();
        let addr = server.local_addr().unwrap();
        let mut client_material = trust(dir.path(), client, "server");
        if case == "wrong server pin" {
            client_material.peer_leaf_sha256[0] ^= 1;
        }
        let (target, source) = tokio::join!(
            server.accept([7; 32]),
            dial(&plan, local, addr, host, client_material, context)
        );
        match case {
            "positive" => {
                target.unwrap();
                source.unwrap();
            }
            "wrong client pin" => {
                assert!(target.unwrap_err().to_string().contains("pin mismatch"));
                assert!(source.is_err());
            }
            "wrong server pin" => {
                let source_error = source.unwrap_err().to_string();
                let target_error = target.unwrap_err().to_string();
                assert!(
                    source_error.contains("client handshake failed"),
                    "{source_error}"
                );
                assert!(
                    target_error.contains("server handshake failed"),
                    "{target_error}"
                );
            }
            "wrong hostname" => {
                assert!(source.unwrap_err().to_string().contains("handshake failed"));
                assert!(target.is_err());
            }
            "wrong binding" => {
                assert!(
                    target
                        .unwrap_err()
                        .to_string()
                        .contains("source context mismatch")
                );
                assert!(source.is_err());
            }
            _ => unreachable!(),
        }
        println!("QUIC-PROBE: {case}");
    }
}

#[test]
fn scope_denies_proxy_relay_only_and_non_loopback_before_socket_bind() {
    let proxy = RoutePlan::new(
        &Network::proxy("http://127.0.0.1:8080").unwrap(),
        RoutePreference::Auto,
        Duration::from_secs(2),
    )
    .unwrap();
    let direct = RoutePlan::new(
        &Network::direct(),
        RoutePreference::DirectOnly,
        Duration::from_secs(2),
    )
    .unwrap();
    let relay = RoutePlan::new(
        &Network::direct(),
        RoutePreference::RelayOnly,
        Duration::from_secs(2),
    )
    .unwrap();
    assert!(scope(&proxy, "127.0.0.1:0".parse().unwrap()).is_err());
    assert!(scope(&relay, "127.0.0.1:0".parse().unwrap()).is_err());
    assert!(scope(&direct, "0.0.0.0:0".parse().unwrap()).is_err());
    assert!(scope(&direct, "127.0.0.1:0".parse().unwrap()).is_ok());
}
