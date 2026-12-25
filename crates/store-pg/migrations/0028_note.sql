-- Which team a passed on booking came from. Mail about it is in the language of the team, also to someone who is no longer in it.
alter table booking add column note_of uuid;
