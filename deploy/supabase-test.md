# Splee on Vercel with Supabase

This fork can run Splee's Next.js and Rust services together on Vercel. The managed test configuration disables native registration and background workers. All APIs require a session except sign-in, sign-out and health.

The production service uses a private Postgres schema. Provision a dedicated database login with the schema as owner and set the role's search path to `splee, extensions`. Apply Splee's SQLx migrations against the Supabase session pooler on port 5432 with `SPLEE_MIGRATE_ONLY=true`. The online API uses the transaction pooler on port 6543 with a two-connection pool and no prepared-statement cache. The image patches SQLx to send the unnamed Parse and Bind together across the transaction pooler. Use `sslmode=verify-full` and the Supabase Postgres CA for both connections. The Vercel image sets the certificate path.

Set `SPLEE_MANAGED_TEST=true`, `DATABASE_URL`, `APP_SECRET`, `SUPABASE_URL`, `SUPABASE_PUBLISHABLE_KEY` and `PUBLIC_URL` for the API. Set `NEXT_PUBLIC_SOURCE_URL` so users can obtain the corresponding source. Add the test account in Supabase Auth and provision a Splee user with the same UUID, `password_hash='!none'` and an organization membership.

Create the private `splee-outreach-materials` bucket. Give the Supabase test user's restricted JWT role permission to read the bucket's objects. Splee checks project membership before fetching a file with that user's token. Keep the Supabase privileged key out of the web and API deployment. The runtime keeps the user token encrypted in the short-lived Splee session.

Import AladinOutreach records into their matching Splee project and campaigns. The `outreach_source_records` table preserves source leads, LinkedIn contacts and lists. The history table preserves source data by campaign. For PDFs, record the private object paths and matching SHA-256 digests in `outreach_campaign_documents`. The app stores new results by campaign and, optionally, by step.

Imported list membership is independent of native campaign assignment. The `outreach_list_leads` and `outreach_list_companies` tables associate imported list segments with their member records. Compute memberships from the original AladinOutreach list IDs when importing.
