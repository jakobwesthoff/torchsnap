# torchsnap-gadget-sql

What a gadget's SQL may use. It holds the allowlists, the replacements of
the functions a gadget may not call, the limits of a statement and the
size bound of a gadget's database.

## How it works

The host (`torchsnap-core`) and the SQL fake of the gadget SDK's `testing`
feature both call these functions on their own connection. A gadget's
tests therefore meet the rules the host keeps.

`restrict` puts the rules on a connection: it replaces the functions a
gadget may not call, installs the authorizer with the pragma and function
allowlists, and limits the depth of triggers. The other modules hold the
parts: `limits`, `size`, `migrate` (the loop that runs a gadget's
migrations), `vacuum`, `statement` and `batch` (a statement run for many
rows, and the statements refused while a transaction resource is open).

The crate is empty on WebAssembly: no gadget links SQLite, and its
dependencies are for native targets only.

## Getting started

1. Open a connection and restrict it.

   ```rust
   torchsnap_gadget_sql::restrict(&conn)?;
   ```

2. Bound the database's size with the call the SDK's test harness makes.

   ```rust
   torchsnap_gadget_sql::size::bound(connection, sql.database_bytes())?;
   ```

3. Run the migrations the manifest lists.

   ```rust
   torchsnap_gadget_sql::migrate::run(&connection, &named, &|| false)
   ```

4. To decide on a function, name it in `ALLOWED_FUNCTIONS` or
   `DENIED_FUNCTIONS` in `src/policy.rs`. The tests run each workspace's
   SQLite through `undecided_functions`, so a function a new SQLite adds
   fails until a list names it.

## Where to look next

- `src/lib.rs`: `restrict`.
- `src/policy.rs`: the allowlists and the authorizers.
- `src/limits.rs`: the limits of statements and migrations.
- `gadgets/gadget-sdk/src/testing/manifest.rs`: where the SDK's fake
  applies the same rules.
