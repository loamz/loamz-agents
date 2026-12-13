# Governed query files

Set `LOAMZ_AGENTS_QUERY_FILES_DIR` on the Agents server to the same shared filesystem root configured as the sandbox service's data root. The server creates and exclusively locks its `query-files` subdirectory. Give each Agents server and sandbox pairing a separate root for query files. Use the sandbox image with PyArrow from this checkout and deploy Data with Arrow streaming support.

A conversation agent with both `loamz-data.query` and `run_python` may ask `loamz-data.query` for `output="file"`. Select just the needed rows and columns in SQL. The host requests an Arrow export from Data using the user's scoped credential and streams it through Data's authenticated result endpoint. The file and compact schema, row count and path receipt share the 8 MiB query result allowance with inline query replies. The whole reserved size counts on failed transfers too.

Receiving a file switches this run's Python calls to a fresh interpreter. Its private read-only mount appears at `/workspace`. Use `/tmp` for scratch files. The regular conversation interpreter and its existing variables are available again in a later ordinary run. The file run's variables and files end with the run. Only the host holds the Data credential.

The host asks Data to check access before each file-run Python call and again before returning its output. When a check fails, the host discards the output and retires the interpreter and its files. Normal completion and cancellation retire the file run too. On startup the host retries cleanup for any remaining run folders. Python output released while access was valid is part of the conversation.

Data retains its separate export until the first cleanup pass more than 24 hours after completion, or until cleanup after erasure. The cleanup loop runs about once a minute. Reading the export or deleting the Agents workspace leaves Data's retention clock unchanged.
