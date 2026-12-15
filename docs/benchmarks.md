# Benchmarks

Local loopback, release build, Windows 11, `buddy-cli get <url> -c 8`.

| Test | Result |
|---|---|
| 2 GiB file from the test server, 8 connections | 3.2 s (about 650 MB/s), SHA-256 identical to the source |
| 8 MiB at 1 MB/s per connection, 1 vs 8 connections | at least 6x faster with 8 (asserted in `tests/engine.rs`) |

Real-network comparison with a browser still needs doing on a real connection.
