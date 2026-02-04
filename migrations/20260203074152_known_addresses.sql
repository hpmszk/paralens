-- Add migration script here
CREATE TABLE address_labels (
  chain_id   BIGINT NOT NULL,
  address    BYTEA  NOT NULL,
  label      TEXT   NOT NULL,
  name_tag   TEXT,
  source     TEXT   NOT NULL DEFAULT 'etherscan',
  created_at TIMESTAMP DEFAULT now(),
  updated_at TIMESTAMP DEFAULT now(),

  PRIMARY KEY (chain_id, address)
);

CREATE INDEX idx_address_labels_label ON address_labels(label);