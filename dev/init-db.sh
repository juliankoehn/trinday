#!/bin/sh
# The server connects as a plain role, because superusers bypass row-level security.
set -e
psql -v ON_ERROR_STOP=1 -v password="$POSTGRES_PASSWORD" -U postgres <<'SQL'
create role calendar login password :'password';
create database calendar owner calendar;
create database calendar_test owner calendar;
SQL
