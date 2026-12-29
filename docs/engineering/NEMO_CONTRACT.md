# Contract between Kelp and Nemo, version 1

Nemo serves HTTPS. Kelp opens no HTTPS connection and reads a verified local copy of a
signed release. The formats are the ones `Nemo-delivery` c976c2e implements. Nothing in
Nemo was changed. Tested by `tools/nemo_contract_qa.py`.

| Topic | Contract | State |
|---|---|---|
| Item metadata | `items.dat`: ASCII `NEMO`, u16 format, u32 length, JSON | Real, tested |
| Asset manifest | `GET /cache/registry/manifest.json`, digests of the catalog and every asset | Real, tested |
| Downloads | `GET /cache/sha256/HEX`, immutable. Ranges with `If-Range` | Real, tested |
| Integrity | Release ID is the manifest's SHA-256. Ed25519 signature at `/cache/registry/signature.bin` | Real, tested |
| Cache validation | Strong `ETag`, `If-None-Match` gives 304 | Real, tested |
| Version negotiation | `format` in manifest and catalog. Kelp accepts 1 and names anything else | Real on Kelp's side. Nemo offers one format only |
| Authentication | Content is public and signed. Login stays on the private control socket | Unchanged |
| Health, readiness | `GET /healthz` gives 200 `ready`, otherwise 503 | 200 tested, 503 not tested here |

## Rules

1. The operator gives Kelp the release ID and the public key, never obtained from the
   server that delivers the release.
2. A copy tool writes the manifest last, so an interrupted copy cannot be used.
3. Kelp checks every byte at start. Nemo may be down.
4. Items the server uses must be built-in, not deprecated, and keep key and stack size.
   Otherwise the start fails.
5. New items are counted and not activated, until their IDs are verified on a client
   and Kelp implements them.
6. Only publish assets you may distribute. Nemo's format 1 has no license field, so
   keep the record with the source of the release.

```sh
kelp-server dev nemo-verify --in COPY --key PUBLIC_HEX --release RELEASE_ID
```

For the listener set `KELP_QA_NEMO_COPY`, `KELP_QA_NEMO_KEY` and `KELP_QA_NEMO_RELEASE`.
It logs `source=Release("...")`.

## Stand-in

`integrations::nemo::MockNemo` stays for offline tests. It uses Kelp's own document
formats, which Nemo does not produce. Success with it says nothing about Nemo.

## Missing

- Changing the release while the server runs. Restart instead.
- A license field and a list of supported formats on Nemo's side.
- The one-time ticket and maintenance text of the `Nemo` trait have no HTTPS endpoint.
