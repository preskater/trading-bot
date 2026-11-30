DROP TABLE "todos";
-- #[toasty::breakpoint]
CREATE TABLE "session_records" (
    "token_hash" BLOB NOT NULL,
    "expires_at" BIGINT NOT NULL,
    PRIMARY KEY ("token_hash")
);
-- #[toasty::breakpoint]
CREATE TABLE "audit_logs" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "at" BIGINT NOT NULL,
    "action" TEXT NOT NULL,
    "detail" TEXT NOT NULL,
    "outcome" TEXT NOT NULL
);
-- #[toasty::breakpoint]
CREATE TABLE "instruments" (
    "pair" TEXT NOT NULL,
    "kraken_key" TEXT NOT NULL,
    "ws_name" TEXT NOT NULL,
    "base" TEXT NOT NULL,
    "quote" TEXT NOT NULL,
    "pair_decimals" BIGINT NOT NULL,
    "lot_decimals" BIGINT NOT NULL,
    "order_min" TEXT NOT NULL,
    "cost_min" TEXT NOT NULL,
    "status" TEXT NOT NULL,
    "updated_at" BIGINT NOT NULL,
    PRIMARY KEY ("pair")
);
-- #[toasty::breakpoint]
CREATE TABLE "orders" (
    "client_order_id" TEXT NOT NULL,
    "tx_id" TEXT,
    "user_ref" BIGINT NOT NULL,
    "pair" TEXT NOT NULL,
    "side" TEXT NOT NULL,
    "order_type" TEXT NOT NULL,
    "price" TEXT,
    "volume" TEXT NOT NULL,
    "filled" TEXT NOT NULL,
    "status" TEXT NOT NULL,
    "note" TEXT,
    "created_at" BIGINT NOT NULL,
    "updated_at" BIGINT NOT NULL,
    PRIMARY KEY ("client_order_id")
);
-- #[toasty::breakpoint]
CREATE INDEX "index_orders_by_status" ON "orders" ("status");
-- #[toasty::breakpoint]
CREATE TABLE "watchlist_entries" (
    "pair" TEXT NOT NULL,
    "position" BIGINT NOT NULL,
    PRIMARY KEY ("pair")
);
