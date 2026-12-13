-- Finding passages in PostgreSQL without reading the collection. Both tables are made from `chunks` and can be made again from it: to
-- change one, give it a new name and drop the old. SQLite does not have them, so they are not among the migrations.

-- For the words of a question. The rows are kept short (the words themselves lie outside, the index has them), because counting in how
-- many passages a common word is visits most of the rows.
CREATE TABLE IF NOT EXISTS passage_words (
    document_id TEXT NOT NULL,
    position BIGINT NOT NULL,
    collection_id TEXT NOT NULL,
    length INTEGER NOT NULL,             -- words in the passage, repeats counted
    words TEXT[] NOT NULL,               -- the same words, each once
    PRIMARY KEY (document_id, position),
    FOREIGN KEY (document_id, position) REFERENCES chunks (document_id, position) ON DELETE CASCADE
) WITH (toast_tuple_target = 128);
CREATE INDEX IF NOT EXISTS passage_words_word ON passage_words USING gin (words);
CREATE INDEX IF NOT EXISTS passage_words_collection ON passage_words (collection_id) INCLUDE (document_id, length);

-- For the meaning of a question. Every vector of the collection is compared, so nothing is missed; what makes it fast is that they are
-- half as long as in `chunks` (16 bits a number) and lie in the rows themselves (STORAGE MAIN).
CREATE TABLE IF NOT EXISTS passage_vectors (
    document_id TEXT NOT NULL,
    position BIGINT NOT NULL,
    collection_id TEXT NOT NULL,
    model TEXT NOT NULL,                 -- vectors of different models cannot be compared
    vector HALFVEC STORAGE MAIN NOT NULL,
    PRIMARY KEY (document_id, position),
    FOREIGN KEY (document_id, position) REFERENCES chunks (document_id, position) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS passage_vectors_collection ON passage_vectors (collection_id, model);
