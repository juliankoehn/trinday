-- Where an account is, for providers that everyone can run. Empty for the others.
alter table connection
  add column server text not null default '',
  drop constraint connection_workspace_id_provider_account_key,
  add unique (workspace_id, provider, server, account);
