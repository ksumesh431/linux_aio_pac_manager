# Upgrade and restore fixtures (S22)

- `starter.sql` is the frozen S00 starter schema (three framework migrations and
  one harmless user/cache row) used to rehearse a first-release forward
  migration with a verified pre-migration backup.
- `prior-0.1.0.sql` is the frozen pre-packaging `0.1.0` candidate schema with
  representative rows for every available backend profile, custom and retired
  sources, a removed copy, an unresolved operation and no secrets. It is used
  to prove schema/receipt preservation, transactional migration rollback,
  verified restore, displaced-state retention and manifest reconciliation.

No production keys, personal paths or real user data are stored here.
