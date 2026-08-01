CREATE TABLE users (
  id text PRIMARY KEY,
  name text NOT NULL,
  role text NOT NULL,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);
