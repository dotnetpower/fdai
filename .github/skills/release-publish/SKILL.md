---
name: release-publish
description: "Take a merged FDAI Console version to DEV, and after the user's approval to RC and RELEASE, with checks between the channels. Use for release order, signing, DEV publication checks, and promotion (게시, DEV에 올려줘, RC로 올려줘, RELEASE 승격, 버전 배포)."
argument-hint: "The version or pull request, and the channel"
---

# Publish a Console version

Merging is covered by `pr-delivery`. This skill starts before the merge, with the signature.

1. **Before the merge.** The branch contains the current `main`. When the framework surface changed, the
   integrity list needs a new signature; the commit hook makes one where the signing key exists. Merge pull
   requests one after another when they touch the same files.
2. **DEV is automatic.** After CI passes on `main`, `release-hub-publish.yml` signs the images and
   publishes to DEV, never further. The run is listed under the newest commit of `main`, which may not be
   the commit it publishes. Wait with one background command, not with repeated looks:

   ```bash
   gh run list --workflow release-hub-publish.yml --limit 5
   gh run watch <run-id> --exit-status
   ```

3. **Check DEV.** The version is in the Release Hub on DEV, the published commit is the merged one, and the
   images are signed. For a change of installation, update, or database, also install it new and update an
   existing installation (`azure-test-resources`). A published version number cannot be used again; a
   fix needs the next number.
4. **RC and RELEASE need the user's own words, each time.** Approval for one channel or version does not
   cover the next one. Before asking, say what was proven, what was not, and which version can be
   returned to. Promotion reuses the images that were tested:

   ```bash
   gh workflow run release-hub-publish.yml --ref main -f version=<X.Y.Z> \
     -f promote_channel=RELEASE_CANDIDATE -f skip_build=true
   ```

5. **Read the channel again** after the run and report the version on DEV, RC and RELEASE.
