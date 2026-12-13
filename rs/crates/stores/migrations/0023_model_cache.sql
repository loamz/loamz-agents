-- An answer exactly as the model gave it, sealed thoughts and all, for as long as the model is shown it; '' when its text and calls say it all.
ALTER TABLE messages ADD COLUMN original TEXT NOT NULL DEFAULT '';
-- How long the conversation is for the model, as its provider counted at the place `measured_to`; 0 when nobody has.
ALTER TABLE sessions ADD COLUMN measured BIGINT NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN measured_to BIGINT NOT NULL DEFAULT 0;
-- The part of the input that the provider still had from before. It is in `input_tokens` too.
ALTER TABLE tasks ADD COLUMN cached_tokens BIGINT NOT NULL DEFAULT 0;
ALTER TABLE token_usage ADD COLUMN cached_tokens BIGINT NOT NULL DEFAULT 0;
