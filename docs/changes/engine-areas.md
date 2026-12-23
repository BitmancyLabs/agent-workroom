- Contributors: the engine's files (`crates/workroom/src/engine`) are sorted into areas, each of which may use the ones
  below it. `tests/checks/test_engine_areas.py` refuses a new call from a lower area up to a higher one and names it, and
  a new file is given an area there. The calls that go up still are listed in the test, and the list only gets shorter.
