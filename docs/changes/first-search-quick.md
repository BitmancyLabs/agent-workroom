- The first search of all conversations (Ctrl K, and agents' `search_sessions`) is about as quick as the next ones, also for
  words that are rare or nowhere: with 30,000 texts and nothing of the database in the computer's memory, 0.04 seconds in
  place of 3. An index in the database names the texts that may hold the words, and only those are read; what is found
  stays the same. It is built in the background after the update, and until then a search works as before. Words of two
  letters still have every text read ([docs/architecture.md](docs/architecture.md), "Finding what was said").
