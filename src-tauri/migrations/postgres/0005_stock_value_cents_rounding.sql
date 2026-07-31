-- Postgres's round(double precision) uses round-half-to-even (banker's
-- rounding), while SQLite's ROUND() uses round-half-away-from-zero -- so the
-- same stock_qty/cost_price_cents pair could silently disagree by exactly 1
-- cent between the two independently-generated copies of stock_value_cents
-- on an exact .5-cent boundary (this column is never pushed or pulled, so
-- nothing would ever reconcile the drift). Postgres's numeric type's round()
-- DOES use round-half-away-from-zero, matching SQLite -- cast through
-- numeric to make both databases agree, including for negative stock_qty
-- (nothing prevents adjust_stock from taking stock below zero, and
-- round-half-away-from-zero is the sign-symmetric behavior for that case).
ALTER TABLE products DROP COLUMN stock_value_cents;
ALTER TABLE products ADD COLUMN stock_value_cents integer GENERATED ALWAYS AS (ROUND((stock_qty * cost_price_cents)::numeric)::integer) STORED;
