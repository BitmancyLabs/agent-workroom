- An agent can work in a big project. A task's copy could hold 4 GB and 200,000 files on every computer, so in a bigger
  folder no task could start. It may now hold the project's own size and 4 GB more for what is built there, up to a tenth
  of the disk. `machine.copy_size` says another number of GB, or none, for bigger projects and for builds that need more
  than 4 GB. A folder that is too big says where to allow more, and a big project whose copy the disk has no room for is
  told so before the copy is made ([docs/agents.md](docs/agents.md)).
