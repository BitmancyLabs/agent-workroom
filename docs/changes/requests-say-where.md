- The page names the open organization with each of its requests (`workroom-org: ID`), and Workroom knows for each request
  which organization its thing is in. Nothing is refused by it yet: `GET /api/places` counts the requests that name none,
  or a thing of another organization, so that a program that would be refused later can be found first.
