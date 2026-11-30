-- Who saved each segment, and whether the rest of the team sees it.
ALTER TABLE segments ADD COLUMN user_id TEXT;
ALTER TABLE segments ADD COLUMN shared INTEGER NOT NULL DEFAULT 1;
