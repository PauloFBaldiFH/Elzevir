# Review packet delivery

- Goal: let Paulo download the Portuguese v7.3 prompt, prior diagnosis and reproduction script together.
- Done: the packet and review copies are in this draft. Use `git log -1 -- tools/review-v73` for the delivery commit.
- Next: download the archive. Keep the PR in draft to avoid automatic merging.
- Decisions: keep original filenames in the ZIP and provide plain text copies for inspection. The historical findings require revalidation.
- Dead ends: the chat artifact download failed.
- How to check: run `unzip -t tools/review-v73/Elzevir-v7.3.zip` and compare extracted files with the review copies.
