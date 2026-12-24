-- What the user reads the app in, for what the server writes into their calendars. Empty until an app says it.
alter table app_user add column lang text;
