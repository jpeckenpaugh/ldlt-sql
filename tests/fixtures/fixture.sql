PRAGMA journal_mode=DELETE;
PRAGMA synchronous=FULL;

DROP TABLE IF EXISTS posts;
DROP TABLE IF EXISTS users;

CREATE TABLE users (
  id    INTEGER PRIMARY KEY,
  name  TEXT,
  role  TEXT
);

CREATE TABLE posts (
  id      INTEGER PRIMARY KEY,
  user_id INTEGER,
  title   TEXT
);

INSERT INTO users (id, name, role) VALUES
  (1, 'Ada', 'admin'),
  (2, 'Ben', 'editor'),
  (3, 'Cia', 'editor'),
  (4, 'Dev', 'viewer'),
  (5, 'Eve', 'viewer'),
  (6, 'Fin', 'viewer'),
  (7, 'Gia', 'admin'),
  (8, 'Hal', 'editor');

INSERT INTO posts (id, user_id, title) VALUES
  (1, 1, 'Welcome'),
  (2, 2, 'Second post'),
  (3, 1, 'SQLite notes'),
  (4, 3, 'Draft'),
  (5, 5, 'Hello world'),
  (6, 8, 'Status update'),
  (7, 4, 'Final post');
