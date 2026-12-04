//! Explicit local assignments in a create-only directory namespace. No stock
//! admission, inventory, stage, or relay access is granted by this module.
use super::{
    fence::{OwnerFence, directory_id, file_id, local_path},
    identity::{make_directory, new_private, open_private},
    source_file::open_object,
    target_preflight::portable_component,
};
use anyhow::{Context, Result, ensure};
use rusqlite::params;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const NAMESPACE: &str = ".ferroc-fleet-scope-namespace-v1";
const BINDING: &str = "binding-v1.json";
const MAX_RECORD: u64 = 16 * 1024;

fn directory_chain(path: &Path) -> Result<Vec<File>> {
    local_path(path)?;
    let names: Vec<_> = path.ancestors().collect();
    ensure!(names.len() <= 65, "directory scope ancestry too deep");
    names
        .into_iter()
        .rev()
        .map(|p| open_object(p, true))
        .collect()
}
fn no_outer_namespace(path: &Path) -> Result<()> {
    for parent in path.ancestors().skip(1) {
        match fs::symlink_metadata(parent.join(NAMESPACE)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e).context("could not check directory namespace ancestry"),
            Ok(_) => anyhow::bail!("directory namespace overlaps an existing namespace"),
        }
    }
    Ok(())
}
pub(super) fn scope_name(name: &str) -> Result<()> {
    ensure!(
        name.len() <= 48
            && name
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
        "invalid directory partition name"
    );
    portable_component(name)
}
fn read_record<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let f = open_private(path, false)?;
    let id = file_id(&f)?;
    let mut data = Vec::new();
    f.take(MAX_RECORD + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_RECORD,
        "directory binding record exceeds limit"
    );
    ensure!(
        file_id(&open_private(path, false)?)? == id,
        "directory binding record replaced during read"
    );
    Ok(serde_json::from_slice(&data)?)
}
fn write_record(file: &mut File, value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value)?;
    ensure!(
        data.len() as u64 <= MAX_RECORD,
        "directory binding record exceeds limit"
    );
    file.write_all(&data)?;
    file.sync_all()?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamespaceRecord {
    version: u8,
    id: Uuid,
    path: PathBuf,
    object: String,
    data: String,
    state: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BindingRecord {
    version: u8,
    namespace: Uuid,
    name: String,
    data: String,
    state: String,
    db: String,
    nonce: Uuid,
}

/// The explicitly selected namespace is trusted local configuration. It does
/// not cover unbound trees or protect against same-user rollback or compromise.
#[derive(Clone)]
pub struct DirectoryNamespace {
    root: PathBuf,
    record: NamespaceRecord,
    _held: std::sync::Arc<[File; 3]>,
}

impl DirectoryNamespace {
    /// Create a new private namespace. On partial failure keep the incomplete
    /// objects: open never initializes missing pieces or adopts an old tree.
    pub fn create(path: &Path) -> Result<Self> {
        local_path(path)?;
        let parent = path
            .parent()
            .context("directory namespace needs an existing parent")?;
        let _ancestry = directory_chain(parent)?;
        let parent = fs::canonicalize(parent)?;
        let root = parent.join(
            path.file_name()
                .context("directory namespace needs a name")?,
        );
        no_outer_namespace(&root)?;
        make_directory(&root)?;
        let mut marker = new_private(&root.join(NAMESPACE))?;
        make_directory(&root.join("data"))?;
        make_directory(&root.join("state"))?;
        let record = NamespaceRecord {
            version: 1,
            id: Uuid::new_v4(),
            path: root.clone(),
            object: directory_id(&open_private(&root, true)?)?,
            data: directory_id(&open_private(&root.join("data"), true)?)?,
            state: directory_id(&open_private(&root.join("state"), true)?)?,
        };
        write_record(&mut marker, &record)?;
        drop(marker);
        Self::open(&root)
    }

    pub fn open(path: &Path) -> Result<Self> {
        let _ancestry = directory_chain(path)?;
        let root = fs::canonicalize(path)?;
        no_outer_namespace(&root)?;
        let held = [
            open_private(&root, true)?,
            open_private(&root.join("data"), true)?,
            open_private(&root.join("state"), true)?,
        ];
        let record = read_record(&root.join(NAMESPACE))
            .context("directory namespace binding unavailable")?;
        let this = Self {
            root,
            record,
            _held: held.into(),
        };
        this.check()?;
        Ok(this)
    }

    fn check(&self) -> Result<()> {
        let _chain = directory_chain(&self.root)?;
        let r = &self.record;
        no_outer_namespace(&self.root)?;
        ensure!(
            r.version == 1
                && !r.id.is_nil()
                && r.path == self.root
                && read_record::<NamespaceRecord>(&self.root.join(NAMESPACE))? == *r,
            "directory namespace binding changed"
        );
        for (p, id) in [
            (self.root.clone(), &r.object),
            (self.root.join("data"), &r.data),
            (self.root.join("state"), &r.state),
        ] {
            ensure!(
                &directory_id(&open_private(&p, true)?)? == id,
                "directory namespace object changed"
            );
        }
        Ok(())
    }

    /// A partition is a fresh direct child, never an imported existing root.
    /// State creation is the exclusive same-name claim; failed attempts cannot
    /// be reused. No SQLite fleet journal is created here.
    pub fn create_partition(&self, name: &str) -> Result<()> {
        scope_name(name)?;
        self.check()?;
        let data = self.root.join("data").join(name);
        let state = self.root.join("state").join(name);
        make_directory(&state)?;
        make_directory(&data)?;
        let db = state.join("host.db");
        drop(new_private(&db)?);
        let fence = OwnerFence::acquire(&db)?;
        let mut conn = fence.open_connection()?;
        let record = BindingRecord {
            version: 1,
            namespace: self.record.id,
            name: name.into(),
            data: directory_id(&open_private(&data, true)?)?,
            state: directory_id(&open_private(&state, true)?)?,
            db: conn.fence.database_id().into(),
            nonce: Uuid::new_v4(),
        };
        let tx = conn.connection.transaction()?;
        tx.execute_batch(
            "CREATE TABLE ferroc_directory_scope_v1 (nonce TEXT PRIMARY KEY NOT NULL);",
        )?;
        tx.execute(
            "INSERT INTO ferroc_directory_scope_v1 VALUES (?1)",
            params![record.nonce.to_string()],
        )?;
        tx.commit()?;
        conn.fence.check_connection(&conn.connection)?;
        self.check()?;
        let mut bind = new_private(&state.join(BINDING))?;
        write_record(&mut bind, &record)?;
        drop(bind);
        drop(conn);
        drop(fence);
        self.check_partition(name, &data, &db)?;
        Ok(())
    }

    fn load_partition(&self, name: &str, target: &Path, database: &Path) -> Result<BindingRecord> {
        scope_name(name)?;
        self.check()?;
        let data = self.root.join("data").join(name);
        let state = self.root.join("state").join(name);
        let db = state.join("host.db");
        let _chain = directory_chain(target)?;
        let _db_chain = directory_chain(
            database
                .parent()
                .context("directory database parent missing")?,
        )?;
        local_path(database)?;
        ensure!(
            fs::canonicalize(target)? == data && fs::canonicalize(database)? == db,
            "directory scope or database differs from the assigned partition"
        );
        let record: BindingRecord =
            read_record(&state.join(BINDING)).context("directory partition binding unavailable")?;
        ensure!(
            record.version == 1
                && record.namespace == self.record.id
                && record.name == name
                && !record.nonce.is_nil(),
            "invalid directory partition binding"
        );
        ensure!(
            directory_id(&open_private(target, true)?)? == record.data
                && directory_id(&open_private(&state, true)?)? == record.state
                && file_id(&open_private(database, false)?)? == record.db,
            "assigned directory scope or database object changed"
        );
        Ok(record)
    }

    pub(super) fn partition_paths(&self, name: &str) -> Result<(PathBuf, PathBuf)> {
        scope_name(name)?;
        Ok((
            self.root.join("data").join(name),
            self.root.join("state").join(name).join("host.db"),
        ))
    }

    /// Verify an explicit pair and hold the original native DB fence. The
    /// returned value cannot write, initialize the journal or admit a transfer.
    pub fn check_partition(
        &self,
        name: &str,
        target: &Path,
        database: &Path,
    ) -> Result<DirectoryScopeFence> {
        let record = self.load_partition(name, target, database)?;
        let fence = OwnerFence::acquire(database)?;
        let checked = DirectoryScopeFence {
            namespace: self.clone(),
            record,
            target: target.into(),
            database: database.into(),
            fence,
        };
        checked.verify()?;
        Ok(checked)
    }
}

pub struct DirectoryScopeFence {
    namespace: DirectoryNamespace,
    record: BindingRecord,
    target: PathBuf,
    database: PathBuf,
    fence: OwnerFence,
}
pub(crate) fn require_unmanaged(path: &Path) -> Result<()> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor.join(NAMESPACE)) {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(e) => return Err(e).context("could not check for a managed directory scope"),
            Ok(_) => {
                anyhow::bail!("managed directory requires an explicit targetPartition binding")
            }
        }
    }
    Ok(())
}

pub(super) fn require_unmanaged_destination(
    policy: &crate::config::Policy,
    path: &str,
) -> Result<()> {
    let original = Path::new(path);
    let resolved = policy.resolve(path)?;
    for path in [original, &resolved] {
        require_unmanaged(path.parent().context("target parent missing")?)?;
    }
    Ok(())
}

pub(super) fn require_unmanaged_path(policy: &crate::config::Policy, path: &Path) -> Result<()> {
    require_unmanaged(path)?;
    require_unmanaged(&policy.resolve(path.to_str().context("target path not UTF-8")?)?)
}

pub(crate) fn require_unmanaged_target(target: &Path) -> Result<()> {
    require_unmanaged(target)?;
    require_unmanaged(&fs::canonicalize(target)?)
}

impl DirectoryScopeFence {
    pub(super) fn object_ids(&self) -> [String; 3] {
        [
            self.record.data.clone(),
            self.record.state.clone(),
            self.record.db.clone(),
        ]
    }

    pub(super) fn open_observation_connection(&self) -> Result<super::fence::FencedConnection> {
        self.verify()?;
        self.fence.open_observation_connection()
    }

    pub(in crate::fleet) fn open_host_connection(&self) -> Result<super::fence::FencedConnection> {
        self.verify()?;
        self.fence.open_connection()
    }

    pub(super) fn check_destination(
        &self,
        policy: &crate::config::Policy,
        path: &str,
    ) -> Result<()> {
        let target = self.namespace.root.join("data").join(&self.record.name);
        ensure!(
            directory_id(&open_private(&target, true)?)? == self.record.data,
            "bound target directory object changed"
        );
        let destination = policy.resolve(path)?;
        ensure!(
            destination != target && destination.starts_with(&target),
            "transfer destination outside the bound directory scope"
        );
        Ok(())
    }

    pub fn verify(&self) -> Result<()> {
        ensure!(
            self.namespace
                .load_partition(&self.record.name, &self.target, &self.database)?
                == self.record,
            "directory partition binding changed"
        );
        let db = self.fence.open_observation_connection()?;
        ensure!(
            db.fence.database_id() == self.record.db
                && db.fence.database_parent_id()? == self.record.state,
            "directory partition fence identity changed"
        );
        let mut stmt = db.connection.prepare("SELECT CASE WHEN typeof(nonce)='text' AND length(CAST(nonce AS BLOB))=36 THEN nonce ELSE NULL END FROM ferroc_directory_scope_v1 LIMIT 2")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, Option<String>>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(
            rows.as_slice() == [Some(self.record.nonce.to_string())],
            "directory partition database nonce differs"
        );
        db.fence.check_connection(&db.connection)?;
        ensure!(
            self.namespace
                .load_partition(&self.record.name, &self.target, &self.database)?
                == self.record,
            "directory partition binding changed after database observation"
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "directory_scope_tests.rs"]
mod tests;
