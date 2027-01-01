- An **"always allow" for a tool ends also when the tool was changed while Workroom was not running**, in a text editor
  or with `workroom config`: the next start takes it out, and the agent asks again. The same goes for what was allowed in
  a project that was moved to another organization meanwhile. The first start with this version takes nothing out.
