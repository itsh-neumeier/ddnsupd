# UniFi mit DNSupd und Hetzner

Dieser Dienst ist ab DNSupd 0.2.0 in den Release-Images enthalten.
Siehe [Installation](installation.md) und [Portainer-Upgrade](portainer.md).

UniFi meldet seine öffentliche WAN-IP an DNSupd. DNSupd aktualisiert damit den
festgelegten A- oder AAAA-Record über den gespeicherten Hetzner-Cloud-Zugang.
Auf dem Router ist kein zusätzlicher Container erforderlich.

## DNSupd vorbereiten

1. Stelle DNSupd unter einer vom Gateway erreichbaren HTTPS-Adresse mit gültigem
   Zertifikat bereit, zum Beispiel `dnsupd.example.org`. Der Name des
   Update-Dienstes sollte auch beim Ausfall der zu aktualisierenden Verbindung
   erreichbar bleiben. Leite `/nic/update` unverändert an den bestehenden
   Web-Port weiter. PostgreSQL und Provider-Engine bleiben intern.
2. Hinterlege deinen Hetzner-Cloud-Zugang unter **Provider**.
3. Öffne **DynDNS2 API** und lege einen Router-Zugang an.
   Beispiel: Zone `neumeier.cloud`, zugehörige Hetzner-Zonen-ID, relativer Name
   `trmnl`. Er darf genau `trmnl.neumeier.cloud` aktualisieren.
4. Speichere den einmalig angezeigten Benutzernamen und das Passwort. Das sind
   eigene Router-Zugangsdaten; verwende hier keinen Setup- oder Hetzner-Token.
5. Deaktiviere automatische Prüfungen vorhandener lokaler A-/AAAA-Zuordnungen
   dieses Namens. Bereits wartende Prüfungen müssen abgeschlossen sein.

Fehlende Records werden bei der ersten gültigen Router-Meldung angelegt.
Bei bestehenden Records bleiben TTL und fremde Werte geschützt: Mehrere Werte
in einem RRSet werden als mehrdeutig abgelehnt. IPv4 und IPv6 sind getrennte
Records. Das Gateway muss eine öffentliche Adresse melden; private Adressen,
CGNAT, linklokale IPv6-Adressen und ungültige Werte werden abgelehnt.

## UniFi einrichten

Öffne **Einstellungen → Internet → WAN → Dynamic DNS**. Ubiquiti dokumentiert
die benötigten Felder im [Handbuch](https://help.ui.com/hc/en-us/articles/9203184738583-UniFi-Gateway-Dynamic-DNS).

| Feld | Wert |
| --- | --- |
| Service | `Custom`, sofern verfügbar |
| Hostname | `trmnl.neumeier.cloud` |
| Username | Der in DNSupd erzeugte Router-Benutzername |
| Password | Das einmalig angezeigte Router-Passwort |
| Server, wenn nur ein Feld vorhanden ist | `dnsupd.example.org/nic/update?hostname=%h&myip=%i` |
| Server, bei getrennten Feldern | `dnsupd.example.org` |
| Request URL / Update URL, bei getrennten Feldern | `/nic/update?hostname=%h&myip=%i` |

Ersetze `dnsupd.example.org` durch deinen tatsächlichen DNSupd-Hostnamen.
Im einzelnen Server-Feld wird kein `https://` vorangestellt; HTTPS muss im
Gateway aktiviert beziehungsweise durch dessen Client verwendet werden.
Dieses Format mit `%h` und `%i` wird auch in der
[UniFi-Anleitung eines DynDNS-Anbieters](https://www.infomaniak.com/en/support/faq/2891/unifi-gateway-configure-infomaniak-dyndns-and-port-forwarding-to-access-your-services-remotely)
beschrieben. Zeigt deine Firmware diese Optionen anders an, prüfe das
resultierende Update-Ziel: `/nic/update?hostname=…&myip=…`.

Falls nur der eingebaute Dienst **dyndns** verfügbar ist, wähle ihn und trage
bei **Server nur den Hostnamen** `dnsupd.example.org` ein. Dieser Profiltyp
erzeugt `/nic/update` und die DynDNS2-Parameter selbst. Hinterlege niemals
Passwörter als URL-Parameter. Der Router übermittelt sie per HTTP Basic Auth.

Ob UniFi IPv6 über diesen Dialog meldet, hängt von Gateway und Firmware ab.
Die DNSupd-Schnittstelle akzeptiert öffentliche IPv6 als `myip`; damit wird
AAAA statt A aktualisiert. Ein erfolgreicher IPv4-Test bestätigt noch keine
IPv6-Meldung des Gateways.

## Ergebnisse und Wiederherstellung

- `good <IP>`: Der gewünschte DNS-Wert wurde geschrieben und erneut gelesen.
- `nochg <IP>`: Der vorhandene Wert stimmt bereits überein.
- `badauth`: Zugang fehlt, ist falsch, abgelaufen oder widerrufen.
- `nohost`: Der Zugang gilt nicht für diesen exakten Hostnamen.
- `notfqdn`: Host-/IP-Parameter sind ungültig oder fehlen.
- `abuse`: Anfragelimit oder Provider-Wartezeit aktiv.
- `911`: Dienst/Provider vorübergehend nicht verfügbar oder eine automatische
  lokale Prüfung verwaltet denselben Record. Prüfe Konto und automatische Jobs.

Die Administration zeigt die letzte Router-Prüfung. Das Audit enthält
Zugangserstellung, Widerruf sowie erfolgreiche und fehlgeschlagene Prüfungen.
DNSupd protokolliert keine Passwörter oder Update-URLs; konfiguriere deinen
Reverse Proxy entsprechend. Die Prüfung bestätigt den Provider-Ursprungswert,
nicht die weltweite DNS-Verteilung oder Erreichbarkeit eines Dienstes.

Zugänge gelten höchstens 365 Tage und können widerrufen werden. Nach einer
Backup-Wiederherstellung sind alle Router-Zugänge deaktiviert. Erzeuge neue
Zugangsdaten und passe UniFi an. Die bestehenden technischen `DDNSUPD_*`-
Konfigurationsnamen und die bisherigen Backup-Dateien bleiben gültig.

## Mehrere Gateways und Token-Verwaltung

Öffne links **DynDNS2 API**. Lege für jedes Gateway einen eigenen Zugang mit
eigenem Hostnamen an. Die Übersicht bietet Bearbeiten (Name, Provider, DNS-Ziel
und Gültigkeit), Token ersetzen, Widerrufen und dauerhaftes Löschen. Bearbeiten
verlängert die Gültigkeit ab dem Speichern und aktiviert widerrufene Zugänge
nicht. Token ersetzen zeigt einen neuen Token einmalig an, macht den alten
ungültig und aktiviert einen noch nicht abgelaufenen Zugang wieder. Abgelaufene
Zugänge müssen zuerst eine neue Gültigkeit erhalten. DNS-Records bleiben bei
Widerruf und Löschen bestehen. Gateways sprechen DynDNS2 per HTTPS-GET mit
Benutzername und Token als Passwort; DNSupd übersetzt in die Hetzner-JSON-API.

## Öffentliche Dienstadresse hinter einem Reverse Proxy

Unter **DynDNS2 API → Öffentliche Dienstadresse** kannst du den gemeinsamen
Gateway-Endpunkt speichern, zum Beispiel `dnsupd.example.org` oder
`https://dnsupd.example.org:8443`. Daraus entstehen die angezeigten UniFi-
Serverwerte, unabhängig von der Adresse, unter der du das Portal öffnest.
Die Adresse wird zentral in der Datenbank und in verschlüsselten Backups
gespeichert. Leer lässt DNSupd die konfigurierte Anwendungsadresse verwenden.
Erlaubt ist eine HTTPS-Adresse ohne Zugangsdaten, Pfad, Query oder Fragment.
Die Einstellung erstellt keine DNS-Records und konfiguriert keinen Proxy;
die Erreichbarkeit, TLS und Weiterleitung von `/nic/update` richtest du dort ein.
