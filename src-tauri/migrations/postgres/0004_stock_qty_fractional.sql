-- Widen stock_qty/low_stock_threshold (products) and qty_delta
-- (stock_movements) from integer to double precision, so weight-based units
-- (e.g. "kg") can hold fractional quantities -- matching the original
-- Firestore schema's unconstrained z.number() for these fields (never
-- z.number().int()). stock_value_cents stays integer cents (it's money),
-- rounded from the now-fractional stock_qty.
--
-- A generated column must be dropped before the columns it depends on can
-- change type, then re-added with an expression that rounds back to whole
-- cents.
ALTER TABLE products DROP COLUMN stock_value_cents;
ALTER TABLE products ALTER COLUMN stock_qty TYPE double precision;
ALTER TABLE products ALTER COLUMN low_stock_threshold TYPE double precision;
ALTER TABLE products ADD COLUMN stock_value_cents integer GENERATED ALWAYS AS (ROUND(stock_qty * cost_price_cents)::integer) STORED;

ALTER TABLE stock_movements ALTER COLUMN qty_delta TYPE double precision;
