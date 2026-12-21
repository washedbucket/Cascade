# Filter lists

`cascade-ads`, `cascade-trackers`, `cascade-malware`, `cascade-phishing` and `cascade-annoyances` are written for Cascade, under this repository's license, and
compiled into SE (`lists::bundled`). Edit the text files directly, in Adblock Plus syntax.

EasyList, EasyPrivacy, the uBlock Origin lists, Fanboy's Annoyance list and AdGuard Turkish can be turned on as
well. They are off by default, downloaded from their authors, and keep their own licences.

Malware and phishing blocking uses two live feeds that SE downloads at run time (see `SOURCES` in `src/filters.rs`);
none of their data is in this repository.
