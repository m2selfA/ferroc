# Capacity-index at the group and cumulative input limits (#90)

The stock Linux CLI (`a95930aa4e2590840c3741f3e3865c0179eda2aa4bb05effca79d88dba1425cb`, 281 Rust/Cargo inputs) ran on 3dv0. The harness generated synthetic archived observations and capacity reports derived from the sealed 17-partition test's single-file plan. The namespace paths were deliberately absent. No live database, relay, or DATA session was used.

| Case | Groups | Members | Referenced input bytes | Exit | Output |
| --- | ---: | ---: | ---: | ---: | --- |
| Compact scale | 49 | 782 | 2,898,161 | 0 | Complete index |
| Exact cumulative limit | 64 | 1,024 | 536,870,912 | 0 | Complete index |
| One byte over | 64 | 1,024 | 536,870,913 | 1 | Empty stdout; aggregate byte limit in group 64 |
| Compact group control | 64 | 782 | 2,911,466 | 0 | All member records match compact scale |
| Compact group control | 65 | 782 | 2,912,353 | 1 | Empty stdout; group-count gate |

The byte count is the total input referenced by the request, including repeated reads of a shared artifact. The exact byte fixture padded valid NDJSON records with JSON whitespace. The one-byte control changed only trailing whitespace in the index request; the parsed request and all group artifacts were unchanged. The dense 65-group control also rejected; the separate compact regrouping confirms the group-count decision without approaching the cumulative byte cap.

An independent audit matched all 1,806 member records in the two main positive runs to archived requests, reports and exact observation/constraint hashes. The first and last member in each run also matched the actual `fleet-dir plan` output. The four main CLI processes had matching loaded-image hashes. Launch-to-reap observations for the compact and exact cases were 0.861 s and 33.901 s, respectively; both had `wait4` peak RSS of 27,912 KiB. Elapsed observations include supervision and loaded-image hashing. The RSS value is the raw child high-water measurement, not an isolated post-exec allocation measurement or a memory bound for realistic input.

3dv0 and the controller verified all 3,884 main archive originals by SHA-256. The controller's first readback was rejected because it expected a data stream for an empty stderr member. The corrected readback verified each zero-length member's hash without rewriting the archive. The compact count control has a separate 71-member manifest. No product source or running service changed.

Acceptance: `artifacts/3dv0-main-development/directory-capacity-index-scale90-v1/acceptance-v1.json`, SHA-256 `b177a9cf230744d4098bee54b82370ca344227f1e43048a9a648f830dd580001`.

The 782 synthetic members exercise the arithmetic minimum partition count for 100,000 new durable jobs at 128 rows per empty database. They are not 782 provisioned databases and do not demonstrate 100,000-file scan, network apply, or production throughput. The next increment should join an index built from real stock capacity reports to independent per-partition catalogs across more than one review group, preserving receipt history and zero-transfer rechecks without giving the index execution authority.
