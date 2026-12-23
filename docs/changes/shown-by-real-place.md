- What Workroom shows an agent of a Hermes or Pi install is now judged by where it really lies. An install folder whose
  name starts in the system's `/usr` but leads out of it (`/usr/../opt/tools`, or a link) is looked through for key
  files (`.env`, `auth.json`) like any other, and Pi's Node or Bun is refused when a link leads it into a private
  folder or to such a file. An install kept in the usual places is shown as before.
