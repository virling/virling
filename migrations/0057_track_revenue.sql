-- Off when the owner chose not to track revenue during setup; hides the Connect payments prompts.
ALTER TABLE sites ADD COLUMN track_revenue INTEGER NOT NULL DEFAULT 1;
