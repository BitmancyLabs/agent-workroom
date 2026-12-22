- Contributors: the page's files no longer import one another in a loop. What opens a task, Settings or New task, the
  notes at the bottom of the page and the record's check are small files in `web-app/src/lib`, below the screens that use
  them, and `tests/checks/test_page_loops.py` refuses a new loop, or a file of `lib/` that uses a screen. Nothing on the
  page changes.
