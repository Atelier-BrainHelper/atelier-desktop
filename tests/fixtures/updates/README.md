# Update fixtures

Signed files for the updater's tests (`src/updates/`), made with
`scripts/test-minisign.py` and a **test key** (`test-key.pem`, whose
secret is public on purpose: it only signs these fixtures and the local
test update). Official builds never trust it.

- `test-key.pub`, `other-test-key.pub`: two test public keys (the second
  signs nothing: a key the app doesn't trust).
- `update.bin`: a pretend download, signed as "atelier 0.2.0 macos-aarch64".
- `real-minisign.bin`, its `.minisig` and `real-minisign-key.pub`: signed
  by the real `minisign` tool (0.12) with a throwaway key whose secret was
  deleted, as "atelier 0.2.0 linux-x86_64": the release workflow's format.
- `stable.json`, `candidates.json`: the same feed of version 0.2.0 (workspace
  format 11), signed as "atelier feed stable" and as "atelier feed
  candidates". There is one feed now (ADR 0043): the second one, the
  candidates' feed of older versions, checks that a feed signed as another
  one is refused.

To make them again (the signatures change, the tests don't):

```bash
cd tests/fixtures/updates
../../../scripts/test-minisign.py sign test-key update.bin "atelier 0.2.0 macos-aarch64"
# then put update.bin.minisig in the feeds, and:
../../../scripts/test-minisign.py sign test-key stable.json "atelier feed stable"
../../../scripts/test-minisign.py sign test-key candidates.json "atelier feed candidates"
```
