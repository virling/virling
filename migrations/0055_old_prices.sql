-- Subscriptions still on the $19 or $79 products, moved to the new prices at their next renewal.
ALTER TABLE billing ADD COLUMN old_price INTEGER NOT NULL DEFAULT 0;
UPDATE billing SET old_price = 1 WHERE founding = 0;
