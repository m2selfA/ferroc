# HistorySession two-host TLS infrastructure preflight — #132

Updated: 2026-11-25. Status: blocked before TLS/application admission.

The requested test IP is134.175.154.64. Read-only inspection found its existing8444 listener owned by panpipe-relay PID2028449. That listener, current services, firewall and trust configuration were left unchanged.

A separate own TCP listener on9444 was bounded in time and recorded by PID2961218/startTicks408114709. Its two loopback HTTP probes returned nonce194fdd187d2c78896b54b923 before and after the external attempts. During the same live generation, actual direct TCP clients on3dv0 and native Windows each timed out after approximately8 seconds. Immediately afterward, the same server PID/startTicks was still live at9.35 seconds and the second local nonce probe succeeded. Its terminal record contains only the two loopback clients. This establishes that the tested external endpoint was unavailable during a working local listener; it does not identify a firewall/cloud/network filtering layer or a product defect.

The own listener was stopped only after checking its exact PID generation and nonce-bearing argv; pidfd observation confirmed exit. Port9444 was no longer listening afterward. Existing8444 retained the same owner. An earlier55-second attempt is retained but is not used alone to establish live-listener timing.

No TLS handshake, HistorySession, source/target approval, DATA operation or target DB access was attempted in this preflight. Consequently there is no positive public two-host HistorySession TLS result. A reachable independent TLS listener/port is still required; the result is not permission to replace8444 or change firewall/production policy.

Sixteen server originals are preserved in archive `7c6af7a5548e9120c1151d705133fc16e993d99038cdc8294a5e174a71775fcf` (6046 bytes). SFTP reported the source absent despite SSH shell inspection confirming it. The unchanged archive was then returned through the same authenticated SSH connection as a bounded read-only byte stream; native Windows SHA-256 and the3dv0 copy agree. Client results remain in the session's actual tool records and the explicit `preflight-record.json` summary. The server archive alone is not claimed to contain native client capture files.

Evidence root: `artifacts/3dv0-main-development/history-twohost-tls132-v1`. #132 remains open/blocked. #133's independent local HTTP MCP work does not close public TLS qualification.
