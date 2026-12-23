- Contributors: signing in to the page is a crate of its own, `crates/signin`: the password and how it is stored, the
  kept sign-ins, the limit on wrong guesses and the first-time setup code. It can be built and tested without the program
  (`cargo test -p signin`) and knows nothing of the web server, which asks it and passes its answers on. Nothing about
  how Workroom behaves changes, and nobody has to sign in again.
- Contributors: no password stands in the source of the sign-in's tests any more; they make one up when they run. A scan
  of the code for written-down passwords so stays silent until there is a real one to find.
