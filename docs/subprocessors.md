# Unterauftragsverarbeiter und angebundene Dienste

Jeder neue Dienst wird vor dem Einbau mit dem Nutzer abgestimmt und hier eingetragen. Anbieterin von Trinday und verantwortlich ist die Kopexa GmbH. Stand 26.12.2026.

## Unterauftragsverarbeiter

| Dienst | Zweck | Daten | Ort | Stand |
| --- | --- | --- | --- | --- |
| Hetzner | Server und Sicherungen | alle, Zugangsdaten verschlüsselt | Deutschland | in Betrieb |
| Hetzner Webhosting | Mails über Buchungen und Links zum Anmelden senden, Antworten lesen | Name und E-Mail von Gast und Gastgeber, Titel, Zeit, Ort und Nachricht. Bei der Anmeldung nur die E-Mail und der Link. Gelesene Antworten löscht der Server, Protokolle des Versands hebt Hetzner höchstens 7 Tage auf | Deutschland | in Betrieb |
| Stripe Payments Europe, Limited | Zahlungen für bezahlte Tarife | Name, E-Mail, Rechnungsanschrift, Tarif, Betrag und Zahlungsdaten, die nur Stripe sieht | Irland, auch USA | in Betrieb |

Die Anmeldung läuft mit FerrisKey auf unserem eigenen Server. Man meldet sich mit Google oder mit einem Link per Mail an. Dort liegen Name, E-Mail, bei Google die Kennung des Kontos und die IP-Adressen der Anmeldungen, bis der Nutzer sein Konto löscht.

## Vom Nutzer selbst verbundene Anbieter

Hier verbindet der Nutzer sein eigenes Konto. Der Anbieter hat die Daten bereits, und wir tauschen nur auf Wunsch des Nutzers Termine mit ihm aus.

| Anbieter | Zweck | Daten | Verbindung |
| --- | --- | --- | --- |
| Google-Anmeldung | anmelden | Name, E-Mail und Kennung, keine Kalender | OpenID Connect, nur `openid email profile` |
| Apple iCloud | Kalender abgleichen | Termine der verbundenen Kalender | CalDAV, nur `https` zu `*.icloud.com`, app-spezifisches Passwort |
| Google Kalender | Kalender abgleichen | Termine und Liste der verbundenen Kalender | Google Calendar API, nur `calendar.events` und `calendar.calendarlist.readonly`. Das Zugriffstoken liegt verschlüsselt auf dem Server und wird beim Trennen bei Google widerrufen |
| Microsoft 365 | Kalender abgleichen | Termine und Liste der verbundenen Kalender | Microsoft Graph, nur `Calendars.ReadWrite` und `offline_access`. Das Zugriffstoken liegt verschlüsselt auf dem Server und wird beim Trennen dort gelöscht. Widerrufen kann es nur der Nutzer bei Microsoft |
| Nextcloud und andere CalDAV-Server | Kalender abgleichen | Termine der verbundenen Kalender | CalDAV, nur `https` zu der Adresse, die der Nutzer eingibt, nie ins interne Netz |

KI-Assistenten wie Claude oder ChatGPT sind keine Unterauftragsverarbeiter. Trinday ruft sie nie auf. Der Nutzer lässt sie selbst zu, legt ihre Rechte fest (Termine sehen, ändern, Trinday einrichten) und trennt sie wieder. Was sie über `/mcp` abfragen, geht dann an ihren Anbieter. Private Termine zeigen nur die Zeit, Buchungen nur Name, Zeit und Stand. Von ihren Schlüsseln liegen nur Hashes auf dem Server.

Das Profilbild lädt die Desktop-App direkt vom Anbieter der Anmeldung, zum Beispiel von Google.

Der Link „Auf der Karte zeigen“ öffnet erst beim Klick des Nutzers openstreetmap.org im Browser, mit dem Ort des Termins als Suche. Ohne Klick erfährt der Dienst nichts.

Die Desktop-App von GitHub fragt beim Start und alle sechs Stunden dort nach einer neuen Version und lädt sie herunter. GitHub (Microsoft, USA) sieht dabei die IP-Adresse und die Version der App, aber kein Konto und keine Termine.

Der Server selbst fragt alle zehn Minuten bei GitHub nach einer neuen Version. GitHub sieht dabei nur seine IP-Adresse.

Im Browser setzt der Server nur Cookies, die für die Anmeldung nötig sind. Er merkt sich zu jeder Anmeldung Name und E-Mail für 30 Tage oder bis zum Abmelden, und nie ein Token des Anmeldedienstes.

Feiertage liegen fest in der App (`scripts/build-holidays`, Daten von Vacanza Holidays, MIT-Lizenz). Dafür wird kein Dienst gefragt.
