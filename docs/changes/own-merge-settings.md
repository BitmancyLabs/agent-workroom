- A repository's own settings for merges no longer stop a Finish, an Update or a pull request. `merge.ff = false` stopped
  every Finish, `merge.ff = only`, `merge.verifySignatures` and a branch's `mergeOptions` many of them. With
  `merge.autoStash`, a Finish that met a clash moved your edits that are in no commit into `git stash`, and said that
  nothing had changed; they stay where they are now. And with `rerere.autoUpdate`, an update that met a clash git had seen
  before was not made. Your settings stay as they are, and hold for your own merges.
