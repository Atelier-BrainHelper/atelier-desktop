# Update fixtures

Signed files for the updater's tests (`src/updates/`), made with
`scripts/test-minisign.py` and a **test key** (`test-key.pem`, whose
secret is public on purpose: it only signs these fixtures and the local
test update). Official builds never trust it.

- `test-key.pub`, `other-test-key.pub`: two test public keys (the second
  signs nothing: a key the app doesn't trust).
- `update.bin`: a pretend download, signed as "atelier 0.2.0 macos-aarch64".
- `stable.json`, `candidates.json`: the same feed of version 0.2.0 (workspace
  format 11), signed
  for the Stable channel and for the Release candidates channel.

To make them again (the signatures change, the tests don't):

```bash
cd tests/fixtures/updates
../../../scripts/test-minisign.py sign test-key update.bin "atelier 0.2.0 macos-aarch64"
# then put update.bin.minisig in the feeds, and:
../../../scripts/test-minisign.py sign test-key stable.json "atelier feed stable"
../../../scripts/test-minisign.py sign test-key candidates.json "atelier feed candidates"
```
