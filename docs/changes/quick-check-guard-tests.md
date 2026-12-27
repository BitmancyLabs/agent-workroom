- The **quick check runs the two tests that read every source file** for a call only a few places may make, whatever
  file a change touches. They stand in a module of slow tests and were left to the full check, which then failed for a
  change the quick check had passed.
