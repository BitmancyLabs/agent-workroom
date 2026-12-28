- **Run what failed in CI once more** now says when it does not work. If GitHub refuses it because the key lacks a right,
  the project's check settings say so beside the switch: when GitHub refused it last, which key it is and what that key
  needs. You also get one notification for that key, not one for each check. Both hold for the project's check in its CI
  and for a check that fails on a pull request. The words go away once GitHub runs something again with that key, or when
  you turn the switch off.
