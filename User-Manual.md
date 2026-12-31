# ThetisLink v2.15.0: Gebruikershandleiding

## Inhoudsopgave

1. [Overzicht](#overzicht)
2. [Server configuratie](#server-configuratie)
3. [Server starten](#server-starten)
4. [Client verbinden](#client-verbinden)
5. [Internet-remote via relay](#internet-remote-via-relay-v240)
6. [Chat en probleem melden](#chat-en-probleem-melden-v290)
7. [Bediening](#bediening)
8. [Apparaten](#apparaten)
9. [Yaesu FT-991A / FTX-1](#yaesu-ft-991a--ftx-1)
10. [Diversity ontvangst](#diversity-ontvangst)
11. [DX Cluster](#dx-cluster)
12. [Macro's](#macros)
13. [Naamconventies](#naamconventies)
14. [Probleemoplossing](#probleemoplossing)
15. [Versiegeschiedenis](#versiegeschiedenis)

---

## Overzicht

ThetisLink is een remote bediening voor je SDR. **ThetisLink werkt met elke radio die Thetis of hpsdr-rs ondersteunt, en met de Yaesu FT-991A en FTX-1**: ThetisLink praat met het SDR-programma en niet met de radio erachter, dus de radio die dat programma bedient is de radio die je bedient. Het werkt met twee SDR-programma's:

- **Thetis**: de referentie. Alles wat ThetisLink kan, kan het met Thetis.
- **hpsdr-rs**: een TCI-server voor HPSDR-radio's van een andere maker, op Windows, op Linux en op een Raspberry Pi. Stabiel vanaf hpsdr-rs 0.19.0; nog niet alles wat ThetisLink met Thetis kan, kan al met hpsdr-rs (zie hieronder).

Waar deze handleiding Thetis zegt, bedoelt ze Thetis; wat voor hpsdr-rs geldt, staat erbij. ThetisLink bestaat uit:

- **ThetisLink Server**: draait naast het SDR-programma (Windows; Linux op een pc of Raspberry Pi), bestuurt de radio via TCI
- **ThetisLink Client**: desktop client (Windows en Linux; op macOS vanaf broncode, experimenteel) met spectrum, waterval en volledige bediening
- **ThetisLink Android**: mobiele client app

De server communiceert met het SDR-programma via TCI WebSocket voor zowel besturing als audio. Audio wordt via Opus codec over de versleutelde QUIC-verbinding verzonden met minimale latency.

### Thetis versie

ThetisLink is getest met en vereist **Thetis v2.10.3.15** (officiële release door ramdor). Dit is de basisversie: alle kernfunctionaliteit (audio, spectrum, PTT, TCI besturing) werkt volledig met ongewijzigde Thetis.

Optioneel is er de **PA3GHM Thetis fork** met ThetisLink-specifieke uitbreidingen. Deze uitbreidingen zitten achter de "ThetisLink extensions" checkbox in Thetis (Setup > Network > IQ Stream). Met de vink uit blijft het stock TCI-extensiegedrag behouden, op een paar fixes van fouten in standaard Thetis na, die altijd gelden (zie de release-notes van de fork) (de fork bevat wel een eigen build-tag, release-notes en About-metadata). ThetisLink detecteert automatisch of extensions beschikbaar zijn en schakelt over. Voordelen van de fork:

- Extended IQ-bandbreedte tot **1536 kHz** (stock cap is 384 kHz), per RX selecteerbaar
- Server-side **CTUN auto-recenter**: DDC volgt automatisch de VFO bij snel tunen
- **Diversity auto-null suite**: Auto/Smart/Ultra met live circle-broadcast voor remote tuning
- **`tci_caps_ex` capability broadcast**: clients detecteren beschikbare extensies automatisch
- Filter-preset push (`rx_filter_preset_ex`), per-RX DDC-rate push (`ddc_sample_rate_ex`)
- Extra TCI `_ex` commando's voor NB2, AGC-auto, VFO-swap, FM-deviation, step/preamp att

**hpsdr-rs (stabiel vanaf 0.19.0).** In plaats van Thetis kan de server ook met hpsdr-rs werken, een TCI-server voor
HPSDR-radio's van een andere maker, op Windows, op Linux en op een Raspberry Pi. Vanaf hpsdr-rs 0.19.0 werkt dat
stabiel met ThetisLink. De server
herkent hpsdr-rs aan de regel waarmee het zich meldt, en elk scherm noemt de radiosoftware dan bij zijn naam: het
radiotabblad heet *hpsdr* en "Thetis automatisch starten" heet naar de software. Aan/uit werkt sinds v2.14.3 met een hpsdr-rs van na 0.16.0;
vasthouden sluit hpsdr-rs niet af. Wat hpsdr-rs verder niet aanneemt (automatisch starten, APF, auto-AGC, diversity en
VFO-sync) is grijs en stuurt niets. Bij zenden vult de server eerst 130 ms voordat hij de eerste
audiovraag van een over beantwoordt, zodat een laat pakketje uit die voorraad komt in plaats van een gat te geven; dat
kost 130 ms aan het begin van elke over. De server beantwoordt een audiovraag alleen zolang een ThetisLink-client de PTT
heeft, dus wie hpsdr-rs zelf laat zenden houdt zijn eigen microfoon.

### Distributie

ThetisLink wordt gedistribueerd als een zip bestand met de volgende inhoud (de twee Linux-pakketten zijn aparte downloads ernaast, zie de installatiehandleiding):

| Bestand | Beschrijving |
|---------|-------------|
| `ThetisLink-Server.exe` | Server executable (Windows) |
| `ThetisLink-Client.exe` | Desktop client executable |
| `ThetisLink-2.15.0.apk` | Android client app |
| `Installatie.md`, `Installatie.pdf` | Installatiehandleiding (Nederlands) |
| `User-Manual.md`, `User-Manual.pdf` | Gebruikershandleiding (Nederlands, dit document) |
| `Technische-Referentie.md`, `Technische-Referentie.pdf` | Technische referentie (Nederlands) |
| `Installation.md`, `Installation.pdf` | Installation guide (English) |
| `User-Manual-EN.md`, `User-Manual-EN.pdf` | User manual (English) |
| `Technical-Reference.md`, `Technical-Reference.pdf` | Technical reference (English) |
| `CHANGELOG.md` | Wat er per versie is veranderd |
| `LICENSE` | Licentie (GPL-2.0-or-later) |
| `Apache-2.0.txt`, `OFL-1.1-Source-Code-Pro.txt` | Licenties van de twee lettertypen in de PDF's en van de bibliotheken in de APK |
| `libopus-BSD-3-Clause.txt` | Licentie van de Opus-codec (libopus) die in alle drie de programma's zit |
| `UFL-1.0.txt`, `Hack-Regular.txt`, `emoji-icon-font-MIT.txt` | Licenties van de lettertypen in de server en de desktopclient |
| `WebView2-SDK.txt` | Licentie van de WebView2-loader in de Windows-desktopclient |
| `sbom.spdx.json`, `THIRD-PARTY-LICENSES.html` | De onderdelen van de programma's (SBOM) en de licentieteksten van de Rust-bibliotheken |
| `NOTICE.md`, `ATTRIBUTION.md` | Licentie- en bronvermeldingen |
| `thetislink-relay-source.tar.gz` | Broncode van de relay-server |
| `SHA256SUMS.txt` | SHA-256 checksums voor verificatie van de binaries |

> **Configuratiebestanden:** `thetislink-server.conf` en `thetislink-client.conf` zijn niet bijgesloten. Ze worden aangemaakt zodra je in de server op **Save & Start** klikt, en in de client zodra die zijn instellingen opslaat (in dezelfde map als de exe). Tot dat moment is er geen bestand.

### Systeemvereisten

- **Server:** Windows 10/11 of Linux (x86_64, Raspberry Pi), met Thetis v2.10.3.15 of de PA3GHM fork op Windows, of hpsdr-rs (0.19.0 of nieuwer) op Windows of Linux, en een SDR die dat programma ondersteunt
- **Client:** Windows, Linux (in ontwikkeling) of Android 8+ (macOS vanaf broncode, experimenteel)
- **Netwerk:** WiFi of LAN, UDP poort 4580

---

Deze handleiding gaat ervan uit dat ThetisLink is geinstalleerd en geconfigureerd volgens de **Installatiehandleiding** (`Installatie.md`). Daar vind je: installatie van server, desktop client en Android app, Thetis TCI configuratie, firewall-instellingen en netwerk/port forwarding.

---

### Architectuur

```mermaid
flowchart TB
    subgraph "Thetis PC (Windows)"
        Thetis[Thetis SDR Software]
        Server[ThetisLink Server]
        Thetis <-->|"TCI WebSocket :40001<br>audio + IQ + besturing"| Server
    end
    Server <-->|"QUIC (UDP) :4580"| Desktop[Desktop Client<br>egui]
    Server <-->|"QUIC (UDP) :4580"| Android[Android Client<br>Compose]
    Server <--> Amplitec[Amplitec 6/2<br>COM 19200]
    Server <--> Tuner1[JC-4s / JC-3s Tuner #1<br>MCP2221A USB-HID]
    Server <--> Tuner2[JC-4s / JC-3s Tuner #2<br>MCP2221A USB-HID]
    Server <--> SPE[SPE 1.3K-FA<br>COM 115200]
    Server <--> RF2K[RF2K-S PA<br>HTTP :8080]
    Server <--> UB[UltraBeam RCU-06<br>COM]
    Server <--> Rotor[Rotor: EA7HG / PstRotator / G-1000DXC<br>UDP / MCP2221A]
    Server <--> Yaesu[Yaesu FT-991A / FTX-1<br>COM + USB Audio]
    Desktop <--> Paddle[Morsepeddel<br>MCP2221A USB-HID]
```

Alle audio (RX/TX), IQ spectrum data en besturing gaan via één enkele TCI WebSocket verbinding. ThetisLink gebruikt geen aparte CAT TCP verbinding: TCI dekt alle benodigde commando's, zowel met stock Thetis v2.10.3.15 als met de PA3GHM fork. Geen VB-Cable of andere drivers nodig.

> **Het netwerkpad in beeld:** een geïllustreerde uitleg van hoe audio, spectrum en besturing over het netwerk reizen staat online: **[Het netwerkpad](https://cjenschede.github.io/ThetisLink/Netwerk-uitleg.html)**.

---



## Server configuratie

De basisverbinding met Thetis (TCI/CAT adressen, apparaat COM-poorten) wordt ingesteld tijdens de installatie: zie `Installatie.md`. Hieronder de geavanceerde configuratie-opties.

### DX Cluster

| Instelling | Voorbeeld | Beschrijving |
|---|---|---|
| `dxcluster_server` | `dxc.pi4cc.nl:8000` | DX cluster server adres |
| `dxcluster_callsign` | `PA3GHM` | Callsign voor cluster login |
| `dxcluster_enabled` | `true` | DX cluster aan/uit |
| `dxcluster_expiry_min` | `10` | Spot verlooptijd in minuten |

### Amplitec labels

```
amplitec_label1=JC-4s
amplitec_label2=A2
amplitec_label3=A3
amplitec_label4=A4
amplitec_label5=DummyL
amplitec_label6=UltraBeam
```

> **Belangrijk:** Zie [Naamconventies](#naamconventies) voor speciale integraties.

---

### COM-poorten die een ander nummer krijgen (Windows, v2.14.2)

Windows geeft een USB-serieel apparaat soms een ander COM-nummer, bijvoorbeeld na het omzetten van een kabel naar een
andere USB-poort of hub. De server bewaart bij **Save & Start** daarom naast het COM-nummer ook welk apparaat erachter zit
(fabrikant, product en, als het apparaat er een heeft, zijn serienummer), en zoekt de poort bij de start op dat apparaat.
Is de poort verhuisd, dan neemt de server het nieuwe nummer en schrijft het terug; het log noemt per poort welk apparaat
het is. Kan hij het niet zeker weten (twee gelijke apparaten zonder serienummer), dan gokt hij niet en blijft het oude
nummer staan. Een geluidsapparaat dat onder een ander Windows-nummer terugkomt ("5- USB Audio CODEC" in plaats van
"2- USB Audio CODEC") wordt op dezelfde manier herkend, door de server en door de desktopclient. Op Linux was dit al zo:
daar staat de naam van het apparaat zelf in de instellingen.

## Server starten

1. Start Thetis en schakel TCI in (Setup > Serial/Network/Midi CAT > Network → TCI Server)
2. Start `ThetisLink-Server.exe`
3. Controleer de verbindingsinstellingen
4. Vink de gewenste apparaten aan
5. Klik **Start**
6. De server luistert met QUIC op UDP-poort 4580

### Server UI

De server toont:
- Per zender een lampje in het statuspaneel: rood zolang die zender zegt dat hij zendt; per radio waarom een poort niet opengaat; Thetis als "niet ingesteld" zonder TCI-adres (v2.13.0)
- Een waarschuwing als een antennepositie RX-only is en Thetis op dat moment niet tegen zenden beschermd kan worden; met stock Thetis zet ThetisLink daarvoor Thetis' eigen "Receive only" aan, en zet hij het alleen terug als hij het zelf aanzette (v2.13.0)
- Verbindingsstatus (TCI WebSocket)
- Actieve apparaat vensters (Tuner, Amplitec, SPE, RF2K, UltraBeam, Rotor, Yaesu)
- Macro knoppen (2 rijen van 12)
- Uptime en client info

---

## Client verbinden

1. Start de client.
2. Bij de eerste run scant de client het lokale netwerk via **mDNS** voor draaiende ThetisLink-servers. Gevonden servers verschijnen automatisch in een dropdown.
3. Selecteer een server uit de lijst, óf voer het IP-adres handmatig in (bijv. `192.168.1.2:4580`).
4. Klik **Connect**.

De client ontvangt automatisch:
- Real-time spectrum en waterval
- VFO frequentie, mode en filter
- S-meter waarden
- Apparaat status (Amplitec, UltraBeam, Yaesu, etc.)
- DX cluster spots

### Welke weg de verbinding neemt (v2.13.0)

Naast **Verbonden** staat hoe de verbinding op dat moment loopt. Op de desktop staat
de naam in het hoofdvenster, met een uitleg als je de muis erop houdt; op de telefoon
staan de letters, en een tik toont de naam met de uitleg.

| Letters | Naam | Betekenis |
|---|---|---|
| **L** | Lokaal | Rechtstreeks naar de server op je eigen netwerk |
| **D** | Direct | Rechtstreeks naar de server over internet (een doorgezette poort) |
| **R** | Relay | Al het verkeer gaat via de relay |
| **R** | Relay (koppelen...) | Via de relay, terwijl een rechtstreekse weg geprobeerd wordt (geel) |
| **D+R** | Direct, via relay | Via de relay gekoppeld; het verkeer gaat nu rechtstreeks |
| **L+R** | Lokaal, via relay | Via de relay gevonden; het verkeer gaat over je eigen netwerk |
| **D+R**, **L+R** met een rode **R** | als hierboven | De relay is nu niet bereikbaar; de verbinding loopt rechtstreeks door. Chat en probleem melden wachten tot de relay terug is (v2.13.1) |
| **R (TCP)** | Relay via TCP | Al het verkeer via de relay over TCP: dit netwerk laat geen UDP door. Meer vertraging |

Bij elke weg met de relay erin zijn ook de chat en probleem melden beschikbaar, zolang de relay bereikbaar is. De
server toont dezelfde letters per client.

### Meldingen bij het verbinden (v2.13.0)

- **"De server bewijst niet dat hij het wachtwoord kent"** / **"De server kent het
  wachtwoord niet"**: sinds v2.13 bewijst ook de server dat hij het wachtwoord kent.
  Lukt dat niet, dan weigert de app de server. Het is een oudere server, een verkeerd
  wachtwoord op de server, of er zit iets tussen.
- **"De server draait ... en deze client ..."**: server en app zijn niet dezelfde
  versie of build. Werk de oudste bij.
- **"Server niet bereikbaar"** kan sinds v2.13 ook betekenen dat de andere kant een
  versie van vóór 2.13 draait: die twee komen niet tot een verbinding. Werk server,
  desktop en app tegelijk bij.

### Ontwikkelstand

Er is een ontwikkelstand voor meten en testen, die je met een code opent. Zonder die
stand zijn de gereedschappen ervan er niet. Alleen in die stand vraagt de Android-app om
je locatie; de toestemming staat wel in de app, dus de app-informatie noemt hem.

### Auto-discovery werkt niet (mDNS)

Als de mDNS-dropdown leeg blijft maar handmatig IP invoeren wél werkt: mDNS gebruikt UDP multicast (`224.0.0.251:5353`), wat in sommige situaties niet doorkomt.

- **WiFi-routers met AP-isolation / client-isolation**: multicast tussen clients wordt geblokt. Schakel die optie uit in de router-config of gebruik een bedrade verbinding.
- **Intermittent op WiFi** (werkt direct na opstart, faalt na enkele minuten): typisch een laptop-WiFi-driver / power-management probleem dat de multicast-subscription droopt. Workaround: UTP-kabel, of WiFi-driver bijwerken / NIC uit-en-aan.
- **Cross-subnet**: mDNS heeft TTL=1 en springt niet over routers. Server en client moeten in hetzelfde IP-subnet zitten.

Een handmatig ingevuld IP-adres werkt onafhankelijk van mDNS; je hoeft dus niet te wachten op een fix als dit niet meteen werkt.

---

## Internet-remote via relay (v2.4.0)

Op hetzelfde netwerk (LAN/WiFi) verbindt de client rechtstreeks met de server: daar is geen relay voor nodig. Wil je **over het internet** verbinden vanaf een plek buiten je eigen netwerk, dan zijn er twee wegen:

1. **Port-forward** op de router thuis naar de server-PC (UDP 4580). Werkt alleen als je een publiek IP hebt en de router-config kunt aanpassen.
2. **Relay**. Zowel de server (station) als de client verbinden **naar buiten** met een kleine relay-server op een VPS. Geen port-forward nodig, en het werkt ook achter **CGNAT** (waar de provider je geen eigen publiek IP geeft). Dit is de aanbevolen weg voor internet-remote.

De relay draait op een eigen server (VPS) die je zelf host: hij is niet meegeleverd als kant-en-klare download, maar als broncode + Docker-image (zie de installatiehandleiding en `thetislink-relay/DEPLOY-wss.md`). Eén relay bedient één of meer stations; de server-PC hoeft niet bereikbaar te zijn van buitenaf.

De server bedient beide wegen tegelijk: een client die het adres van de server intypt verbindt rechtstreeks, een client met de relay ingesteld verbindt via de relay. Wil je dat gasten je thuisadres niet te zien krijgen, zet dan op de server **Rechtstreeks verbinden toestaan** uit (bij de relay-instellingen; alleen beschikbaar als er een relay is ingesteld). Dan komt iedereen via de relay binnen, en zoekt de verbinding ook geen rechtstreekse weg. Dit geldt bij de volgende start van de server.

> **De relay proberen zonder zelf te hosten?** Voor de eerste gebruikers die de relay willen uitproberen kan PA3GHM je (op verzoek en zolang er plek is) tijdelijk toevoegen aan een testrelay. Let op: dit is een **tijdelijke server met een beperkt aantal plekken**, dus zonder garantie op beschikbaarheid of continuïteit. PA3GHM mag een verzoek weigeren of ermee stoppen, en een nee hoeft niet uitgelegd te worden. Neem contact op met PA3GHM via [QRZ.com](https://www.qrz.com/db/PA3GHM) (callsign PA3GHM).

### Hoe het verbindt (v2.13.0)

Sinds v2.13 loopt alles (audio, spectrum, bediening en PTT) over **één versleutelde
QUIC-verbinding**, rechtstreeks of via de relay:

- **Aanmelden bij de relay** gaat over een beveiligde WebSocket (**wss**, TCP-poort 443). Daarover lopen ook de chat en probleem melden.
- **De verbinding zelf** loopt over **UDP-poort 443** naar de relay. De relay geeft haar door en kan er niet in kijken.

De relay koppelt de client aan het juiste station op basis van een **room/station-naam** en een **stationsleutel**. Deze gegevens vul je één keer in bij server en client (exacte velden en stappen: zie `Installatie.md`).

```mermaid
flowchart LR
    Client[App] -->|"Stap 1: aanmelden + verbinden :443"| Relay[Relay VPS]
    Relay --> Server[ThetisLink Server]
    Client <==>|"Stap 2: na het wachtwoord rechtstreeks<br>D+R of L+R"| Server
```

**De verbinding zoekt zelf de kortste weg.** Nadat het wachtwoord is gecontroleerd,
probeert de app met hulp van de relay een rechtstreekse weg naar de server. Lukt dat,
dan loopt dezelfde verbinding rechtstreeks verder (**D+R**), zonder onderbreking; staan
app en server achter dezelfde router, dan over je eigen netwerk (**L+R**). Valt de
rechtstreekse weg stil, dan gaat de verbinding terug via de relay (**R**). Wat je ziet
staat bij "Welke weg de verbinding neemt".

### Netwerken die UDP blokkeren (v2.13.0)

Sommige netwerken (hotels, bedrijven, gastnetwerken) laten geen UDP door. De app stuurt
dan dezelfde versleutelde verbinding over de wss-lijn met de relay (TCP 443), zonder
eerst te wachten. Blijft UDP uit, dan meldt de app na ongeveer tien seconden: **"Dit netwerk
laat geen UDP door; ThetisLink gebruikt een noodroute via TCP (meer vertraging)"**. De weg heet dan **R (TCP)**. Op TCP wacht
alles achter een verloren pakket, dus je kunt af en toe een hik horen; het is een
noodroute. Op een netwerk waar UDP werkt merk je er niets van. Er is niets in te
stellen.

### Na een netwerkwissel (v2.13.0)

Wissel je met de telefoon van wifi naar mobiel (of terug), dan begint de app meteen een
nieuwe relaysessie op het nieuwe netwerk, met een paar snelle nieuwe pogingen zolang
het netwerk nog opkomt. De telefoon merkt zelf wanneer het nieuwe netwerk er is en probeert dan meteen opnieuw,
in plaats van op de volgende poging te wachten.

### Relay-beheer (dashboard)

Wie de relay host, heeft een **web-dashboard** voor beheer, bereikbaar via de relay (achter TLS, alleen intern/beveiligd toegankelijk: niet vanaf het publieke internet zonder inlog):

- **Inloggen** met een beheerderswachtwoord (veilig opgeslagen met Argon2id-hashing, niet als platte tekst).
- **Apparaten/stations** beheren: het maximum aantal toegelaten apparaten instellen en apparaten blokkeren.
- **Verbruik en quota** per station en apparaat: dataverbruik zien en per station het maximum aantal apparaten/clients en een maandelijkse datalimiet instellen.
- **Database-backup** knop ("Backup DB"): downloadt een consistente kopie van de relay-database (via `VACUUM INTO`, dus zonder de relay te stoppen). Handig voor een periodieke veiligstelling. Gevoelige beheeracties zoals deze export worden met het IP van de aanvrager in het relay-log genoteerd.

In het `.env`-bestand op de VPS staan het relaytoken (de stationsleutel), de domeinnaam en, met de chat, de chatsleutel; het beheerderswachtwoord en de stationsleutels die je in het dashboard maakt, staan in de database van de relay. Het `.env`-bestand bevat geheimen en hoort **nooit** publiek of in een repository terecht te komen: zie `Installatie.md`.

---

## Chat en probleem melden (v2.9.0)

Er zit een knop **Chat** in de server-GUI en in de desktop-client, en een tabblad **Chat** in de Android-app; de chat zelf werkt alleen via een relay. Daarachter zitten twee dingen die los van elkaar werken: een gespreksruimte voor gebruikers van dezelfde relay, en een knop **Probleem melden** die rechtstreeks naar de beheerder gaat.

Zonder relay is er geen chat: de chat hangt aan je relay-verbinding en gebruikt hetzelfde kaartje. **De relay moet ook aan staan, niet alleen ingevuld**: een adres blijft in je instellingen staan nadat je de relay uitzet, en zonder verbinding is er geen kaartje en dus geen chat. Is er geen relay in gebruik, dan legt het venster achter de knop uit wat de chat is en hoe je er een bereikt. Heb je wél een relay maar draait daar geen chat op (bijvoorbeeld je eigen relay) dan zegt het scherm erachter waarom het leeg is. Ligt de chat plat, dan blijft **al het andere gewoon werken**: audio, PTT, spectrum, de radio. Het venster zegt dan waarom het stil is, en dat is opzet: de chat is het minst belangrijke onderdeel van ThetisLink en mag nooit iets anders ophouden.

### Meedoen, of niet

De eerste keer krijg je een scherm met wat er bewaard wordt en wie de beheerder is. Je kiest zelf onder welke naam je verschijnt. **Een roepletter staat in een openbaar register met je naam en adres**: wil je dat niet delen, kies dan een voornaam of iets anders.

Er zijn twee vinkjes: akkoord, en dat je 16 jaar of ouder bent. Onder de 16 moet een ouder akkoord geven. Zonder akkoord werkt de rest van ThetisLink gewoon; alleen het gesprek is dan niet beschikbaar.

**Melden kan zonder mee te doen.** Wie de chat niet wil, kan nog steeds een probleem melden, dat gaat alleen naar de beheerder en niet naar andere gebruikers.

### Wat er bewaard wordt, en hoe lang

Je gekozen naam en je berichten, met het tijdstip, en sinds v2.14.2 tot welk bericht je station gelezen heeft (voor de teller op de chatknop; dat verdwijnt als je de chat verlaat). Berichten verdwijnen na 90 dagen, en **eerder als de opslagruimte vol raakt**: dan gaan de oudste het eerst. De beheerder kan alle berichten op de server lezen.

Je kunt het altijd intrekken. *Verlaat de chat* haalt je naam weg; je berichten blijven staan zonder naam, zodat gesprekken van anderen leesbaar blijven. Schreef je je roepletter in de **tekst** van een bericht, dan staat die er nog: daarvoor is *verlaat de chat en verwijder mijn berichten*.

Wil je weten wat er over je bewaard wordt, vraag het de beheerder; zijn adres staat op het toestemmingsscherm. **Los van de chat** houdt de relay zelf ook gegevens bij over verbindingen: welk station wanneer verbond en hoeveel verkeer er liep. Dat staat er ook zonder chat en heeft een eigen bewaartermijn; vraag het bij dezelfde beheerder.

### Berichten

Eén ruimte, geen kanalen en geen privéberichten. Elk bericht heeft een tijd, en met **antwoord** kun je op één bepaald bericht reageren, dat verschijnt er dan boven als geciteerde regel. Eén niveau diep: een gesprek blijft een lijst die je van boven naar beneden leest.

**Een tikfout mag je vijftien minuten lang zelf verbeteren.** *Wijzig* bij je eigen bericht zet de tekst terug in het invoerveld; versturen bewaart de verbetering, en bij iedereen wordt het bericht bijgewerkt met *(gewijzigd)* erachter. Na dat kwartier is de knop weg: anderen hebben dan op de tekst gereageerd zoals hij er stond.

**Ongelezen berichten (v2.14.2).** Achter **Chat** staat tussen haakjes hoeveel berichten jouw station nog niet gelezen
heeft. De chatdienst houdt dat bij per station, dus het getal is op elke client hetzelfde: lees je op de telefoon, dan
verdwijnt het ook op de desktop. Het staat er kort na het starten van het programma, zonder dat je de chat opent. Een
bericht telt als gelezen als het nieuwste bericht vijf seconden in beeld was met het chatvenster vooraan (op de
telefoon: de app op de voorgrond); een venster dat open staat maar achter een ander ligt, leest niets.

**Op Android** is de chat een tabblad naast *Radio* en *Apparaten*, met het aantal ongelezen berichten erop. Alles werkt zoals op de desktop. Een melding vanaf de telefoon neemt het log van de app mee (het eigen systeemlog van Android voor de app en het eigen logbestand van de app) en de instellingen van de app, en het meldformulier zegt dat; alleen de beheerder ziet ze. Zolang het chattabblad open is, pauzeert het spectrum, net als op het apparatenscherm.

**Bestanden en foto's kun je hier niet delen**; gebruik daarvoor e-mail. Een bericht is begrensd op 2000 tekens, en die grens heeft een reden: hij houdt logfragmenten uit een ruimte die iedereen leest. Een log hoort in een probleemmelding, waar hij wordt opgeschoond en alleen de beheerder hem ziet.

### Uit de chat verwijderd

De beheerder kan een station uit de chat verwijderen als het onwerkbaar wordt. Dat is een ordemaatregel en geen oordeel: hij kan hem net zo goed weer opheffen.

**Je krijgt het te horen.** In plaats van berichten verschijnt er een regel dat je door de beheerder bent verwijderd. Dat is met opzet zo: een venster dat stilvalt zonder uitleg laat je raden, en dat is erger dan de mededeling. Wordt de verwijdering opgeheven, dan verdwijnt die regel vanzelf zodra je client weer contact maakt: je hoeft niets te doen.

**Het geldt voor het hele kanaal, ook voor melden.** Zolang je verwijderd bent kun je niet meelezen, niet schrijven en ook geen probleem melden. Wil je in die situatie iets kwijt aan de beheerder, gebruik dan het e-mailadres van het toestemmingsscherm.

**Wat je geschreven hebt blijft staan.** Een verwijdering wist je berichten niet; dat is een aparte handeling en die vraagt om een aparte reden.

**Verwijderd worden is niet hetzelfde als zelf intrekken.** Bij intrekken beslis jij, en je naam gaat uit de berichten. Bij een verwijdering beslist de beheerder, en je berichten blijven zoals ze staan. Ze werken ook niet tegen elkaar weg: **de chat verlaten heft een verwijdering niet op.** Zou dat wel zo zijn, dan was de maatregel met twee klikken te omzeilen door wie hem betreft. De keerzijde is dat je stationsnummer op die lijst blijft staan, ook als je verder alles laat wissen: daarom staat het ook op het toestemmingsscherm.

### Probleem melden

De knop zit in het chatvenster en werkt ook als je niet meedoet aan het gesprek.

**Je beschrijving is de melding.** Wat je aan het doen was, wat je verwachtte en wat er in plaats daarvan gebeurde, dat staat in geen enkel logbestand en is precies het deel dat niemand anders kan invullen. De verstuurknop wacht tot er iets staat.

**De log en je instellingen zijn een bijlage met een vinkje.** Dat staat aan, want zonder bijlage zijn de meeste problemen niet te achterhalen, maar het is een vinkje, en zolang het uit staat wordt er niets van je schijf gelezen. Ben je met een server verbonden, dan is er een **tweede vinkje voor de log en instellingen van die server**; die worden op de server zelf opgeschoond voordat ze naar je client komen. Sinds v2.14.2 kan dat ook vanaf de telefoon.

**Beide logs maken een goede melding (v2.14.2).** Een fout is meestal te vinden in de log van de client en die van de
server naast elkaar. Ben je niet verbonden, dan zegt het formulier dat bovenaan; verbind je terwijl het open staat, dan
haalt het de log van de server alsnog op. Verstuur je zonder de log van de server (niet verbonden, het vinkje uit, of
een log die niet volledig aankwam), dan vraagt een venster eerst of je dat zeker wilt, met de reden erbij. Op de server
zelf zegt het formulier dat een melding vanaf een client die met deze server verbonden is vollediger is, want dan gaan
beide logs mee. Onderaan elke melding staat wat er van de andere kant bij zit, of waarom het ontbreekt.

Vóór verzending zie je precies wat er weggaat. **Lees dat na**: het is je laatste kans om iets tegen te houden, en het is de eigenlijke waarborg. Opschonen is nooit volledig.

Wat er meegaat:

- het laatste stuk van je logbestand, met adressen, namen en alles wat op een sleutel lijkt eruit gehaald. Dat geldt voor IP-adressen, e-mailadressen en de map met je Windows-gebruikersnaam, en ook voor **twee namen die er anders doorheen glippen**: het adres van de relay en het adres waarop jouw eigen server bereikbaar is. Draai je die op een DDNS-naam in plaats van een IP-adres, dan wordt ook die naam vervangen: het poortnummer blijft staan, want dát verklaart een probleem en de naam niet;
- je instellingen: het adres van je radio, de COM-poort, de geluidsapparaten, radiomodel en baudrate, en welke vinkjes aanstaan. Samen is dat de opstelling van je station;
- van de server ook **de log van de keer daarvoor**, op dezelfde manier opgeschoond. De server bewaart bij elke start de log van de vorige keer als `thetislink-server.previous.log`, naast de gewone log. Heb je hem herstart omdat er iets misging, dan staat het probleem in die vorige log.

**Op Android komt de log uit twee bronnen.** De systeemlog van je telefoon bewaart maar een paar minuten (die ruimte wordt gedeeld met de hele telefoon) en daarom houdt de app sinds v2.9.0 daarnaast zijn eigen logbestand bij. Dat staat in de eigen opslag van de app, waar geen andere app bij kan, is begrensd op 2 MB met één oudere kopie, en verdwijnt als je de app verwijdert. Er staan **geen wachtwoorden, sleutels of toegangscodes** in. Het adres van je relay schrijven wij zelf als `<relay>`, maar dat is een afspraak op de plekken waar wíj de tekst opstellen: komt een adres binnen in een foutmelding van Windows of van de tegenpartij, dan kan het er wel in staan. **Uit de melding die je verstuurt wordt het altijd geschrapt**: daar zit de opschoning wel in het pad zelf. Het bestand gaat nergens heen uit zichzelf: alleen het laatste stuk gaat mee als je zelf een melding verstuurt met het bijlage-vinkje aan, en dan zie je het eerst.

**Je wachtwoord, je sleutels en je toegangscodes gaan nooit mee.** Alleen instellingen die op een vaste lijst staan worden verstuurd; wat daar niet op staat wordt geweigerd. Op beide platformen wordt het hele instellingenbestand ingelezen en daarna dezelfde lijst toegepast: het is de lijst die het doet, en niet het toeval. Wat daar niet op staat blijft thuis, en onderaan zie je hoeveel instellingen zijn achtergehouden.

De bijlage wordt ingelezen op het moment dat je het vinkje zet, en het formulier zegt hoe oud hij is. Laat je het formulier openstaan terwijl je het probleem opnieuw uitlokt, klik dan op **opnieuw inlezen**: anders stuur je de log van vóór dat moment mee.

### Wat er daarna gebeurt

De melding staat in een postbus op de relay, niet in een archief. De beheerder haalt hem naar zijn eigen computer om hem te onderzoeken en verwijdert hem daar van de server zodra je probleem is opgelost. Wat hij niet ophaalt, verdwijnt vanzelf na 30 dagen.

**Eén ding dat je moet weten over "weg".** Wat je hier laat verwijderen (je naam, je berichten, een melding) gaat weg uit de dienst zelf. De server waarop die dienst draait maakt daarnaast **automatische back-ups bij de hostingpartij**, en hoe lang die bewaard blijven staat niet in de voorwaarden van het pakket. Zolang dat niet is uitgezocht geldt: wissen haalt het uit de chat en uit de postbus, maar het is geen garantie dat er nergens meer een kopie ligt. Dat is eerlijker dan de belofte die hier eerst had kunnen staan.

Van de antwoorden die de beheerder stuurt bewaart hij een kopie op zijn eigen computer, met de datum erbij: bij de melding waar het antwoord bij hoort, dus in hetzelfde bestand als wat jij stuurde. Dat is er zodat hij later nog kan nazoeken wat hij je verteld heeft: de server wist een bezorgd antwoord namelijk na zeven dagen. Wil je weten wat daar over jouw meldingen staat, of wil je dat het weg gaat, vraag het hem. **Voor die kopie op zijn computer geldt geen automatische bewaartermijn**: de termijnen hierboven gelden voor de dienst, niet voor wat hij heeft opgehaald. Dat is met opzet zijn werkkopie, en het is de reden dat vragen de weg is.

**Een melding die hij al heeft opgehaald staat niet meer op de server en kun je niet meer intrekken**: vraag het hem dan.

Je krijgt geen bevestiging dat hij is gelezen. Wél zie je een **antwoord** verschijnen bovenaan je chatvenster zodra hij er een stuurt, ook als je niet meedoet aan het gesprek. Dat antwoord gaat één kant op en is kort; voor alles wat een gesprek nodig heeft is er het e-mailadres op het toestemmingsscherm.

Er geldt een grens van honderd meldingen per station per dag. Opgehaalde meldingen tellen niet mee, dus een geleegde postbus geeft de ruimte meteen terug.

---

## Bediening

### VFO en frequentie

- **Frequentie display:** klik om direct een frequentie in te voeren
- **Stap knoppen:** +/- in stappen van 10 Hz, 100 Hz, 500 Hz, 1 kHz, 10 kHz
- **Scroll wheel:** op het spectrum = 1 kHz stappen
- **Klik op spectrum:** tune naar die frequentie
- **Waterval klik (Android):** tune naar klik-positie

### Band geheugen

Per band wordt automatisch opgeslagen:
- Frequentie
- Mode (LSB/USB/CW/AM/FM/DIG)
- Filter breedte
- NR niveau

Bij bandwisseling worden deze automatisch hersteld. Daarnaast zijn er 5 vrije geheugenplaatsen (M1-M5).

### Mode

Op het hoofd-Radio-tabblad: LSB, USB, AM, SAM, FM. De pop-out-vensters voegen de volledige set toe: LSB, USB, CW-L, CW-U, AM, SAM, FM, DIGU, DIGL. (DATA-FM is een Yaesu-radio-mode, geen Thetis-mode: zie de Yaesu-sectie.)

### CW keyer (v2.0.0)

In CW-mode seint ThetisLink Thetis via TCI (`keyer:0,true,duration_ms;`). De sleutelflanken komen van een peddel aan de desktopclient: zie [Apparaten](#apparaten), sectie "Morsesleutel: peddel op een MCP2221A". Server-log toont elke key-event.

De keyer-snelheid is instelbaar in de client. CW-macro's maak en stop je in Thetis zelf; ThetisLink heeft daar geen eigen bediening voor.

### Filter

De filterbreedte stel je in met de knoppen − en +. Tussen de knoppen staat de breedte
die Thetis op dat moment echt heeft, ook als dat geen stap uit het rijtje is: na
slepen in het spectrum, of met een filter dat in Thetis zelf gekozen is.

Elke druk gaat naar de volgende stap in die richting:
- **CW:** 50, 100, 250, 500, 1000 Hz: het midden (de toonhoogte) blijft staan
- **SSB, DIGU, DIGL:** 1800, 2100, 2400, 2700, 3000, 3300, 3600, 4000 Hz
- **AM, SAM, DSB, DRM:** 4000, 6000, 8000, 10000, 12000 Hz, symmetrisch
- **FM:** geen stappen: Thetis bepaalt de FM-breedte uit de deviatie

In USB en LSB blijft de lage afsnijding staan zolang die tussen 0 en 500 Hz ligt,
het bereik van "Default Low Cut" in Thetis. Ligt hij daarbuiten, dan zet de knop hem
terug op 100 Hz. DIGU en DIGL worden breder of smaller om het midden.

**Filterranden passen bij de mode (v2.13.0).** Een bandgeheugen zet alleen randen
terug die bij zijn mode passen, de server stuurt Thetis alleen randen die bij de mode
passen, en een rand die je in SSB, CW of DIG sleept stopt bij de draaggolf.

**Filter-preset van Thetis (fork):** de PA3GHM fork stuurt de actieve filter-preset (F1, F2, F3, VAR1, VAR2 of NONE) mee over TCI. **ThetisLink gebruikt die melding op dit moment niet:** de clients tonen de breedte die Thetis heeft, niet de naam van de preset, en er is geen knop om een preset te kiezen.

### Volume

- **RX Volume:** ontvangstniveau (TCI `volume` / `rx_volume`). Sinds 2.14.0 is de procent de stand in Thetis: 50 % is 50 in Thetis.
- **TX Gain:** versterking aan het begin van de zendketen, in dB (zie *De zendketen* bij de Yaesu)
- **Drive:** zendvermogen 0-100%
- **Mic AGC:** automatische microfoon gain (aan/uit)

### Noise Reduction & Notch

- **NR:** cyclisch: UIT > NR1 > NR2 > NR3 > NR4
- **ANF:** Auto Notch Filter aan/uit

### PTT (Push-to-Talk)

ThetisLink biedt drie PTT modi:

- **Push-to-talk (spatiebalk):** houd de spatiebalk ingedrukt om te zenden, laat los om te stoppen
- **Toggle:** klik op de PTT-knop om te wisselen tussen zenden en ontvangen
- **MIDI PTT:** aparte MIDI PTT-modus via een toegewezen MIDI controller knop, onafhankelijk van de desktop PTT-modus

**BLE-zendknop (YPC21 / PTT-Z01 en dezelfde klasse), Android en, sinds v2.12.0, ook de desktop:** de knop waar ThetisLink zelf verbinding mee maakt, en de knop van voorkeur. Op de telefoon instellen onder **Instellingen > BT-zendknop**, op de desktop onder de **Server**-tab in de groep **BT-zendknop**; beide met **Knop kiezen**, waarbij je de knop een keer indrukt om hem wakker te maken zodat hij in de lijst komt; koppel hem niet in de Bluetooth-instellingen van Android. De app verbindt uit zichzelf opnieuw nadat de knop buiten bereik is geweest of Bluetooth uit heeft gestaan. Omdat de verbinding van ThetisLink zelf is en niet van het aanraaksysteem, keyt deze knop ook **met het scherm op slot**: hij zit in je hand en je kunt hem loslaten. Buiten bereik wordt de zender losgelaten in plaats van aan gelaten. Op Android vereist dit Android 12 of nieuwer; op de desktop werkt hij met de Bluetooth-adapter die Windows al heeft.

**Android, externe BT remote (ZL-01 of vergelijkbaar):** een Bluetooth-knop die zich gedraagt als externe touch-device kan als PTT-knop gebruikt worden. ThetisLink onderschept de touch-events en mappt ze naar PTT down/up. Werkt alleen als het scherm actief is (aanraak-events worden alleen door Android afgeleverd op een wakker scherm).

**Als de verbinding wegvalt tijdens het zenden (v2.13.0):** houd je PTT ingedrukt en
eindigt de sessie, dan hoor je **drie korte piepjes**, één keer: de zender is uit, ook
als je niet naar het scherm kijkt. Krijgt een druk 3 seconden lang geen antwoord van de
server, dan wordt hij met dezelfde toon beëindigd. Op de desktop moet een toets die je
door een verbroken verbinding heen vasthield eerst los voordat hij weer zendt.

**Alleen de gekozen microfoon (desktop, v2.13.0):** ThetisLink gebruikt alleen de
microfoon die je in de instellingen koos, nooit vanzelf de standaardmicrofoon van
Windows. Is hij er niet, dan staat **Geen mic** op de PTT-knoppen en is zenden uit; zodra
je hem weer aansluit gaat hij vanzelf weer open.

**PTT-spike-onderdrukking (v2.4.0):** op een tablet/laptop met ingebouwde speaker én microfoon in één behuizing kan de inschakel-plop bij PTT-on meegezonden worden. Zet in de client de optie **"Built-in speaker + mic (PTT spike protection)"** aan: bij PTT wordt de speaker direct gemut en worden de eerste milliseconden mic-audio weggegooid, zodat de plop niet uitgezonden wordt. De **mic gate-delay** is apart instelbaar voor Thetis en Yaesu. Laat de optie **uit** bij een headset of goed geïsoleerde audio (0 ms, geen extra latency). Sinds **v2.4.2** blijft de ontvangst-audio van de andere ontvangers hoorbaar tijdens het zenden; de interne-speaker-mute geldt **alleen** wanneer deze spike-protectie-optie aan staat.

### Multi-TX: een microfoon naar meerdere zenders (v2.11.0)

Heb je meer dan een zender (Thetis met een radio, of twee radio's) dan mag er
normaal maar een tegelijk in de lucht. Wie al zendt houdt hem; druk je op een
andere, dan zie je kort **TX op andere radio** en gebeurt er verder niets. Houd
je die knop vast, dan begint hij zodra de eerste vrijkomt.

Met **Multi-TX** aan gaat dezelfde microfoon naar elke gekeyde zender tegelijk,
dus Thetis en beide Yaesu's samen. De vink staat in het **Server-tabblad** en
staat standaard uit. Hij verschijnt pas als er meer dan een zender is: met een
enkele zender valt er niets te verdelen.

Alleen op de desktop; de telefoon keyt altijd een radio.

Elke zender houdt zijn eigen bezet-teken. Weigert de server er een (omdat een
ander station hem vasthoudt, of omdat de radio zelf stopte) dan raakt dat
alleen die zender. De andere blijft gewoon door zenden.

### TX meter (v2.0.0)

Tijdens TX toont de S-meter een TX-meter met:
- **Vermogen** in watts (bijv. `TX  100W`)
- **SWR** kleur-coded: onder 1:2 groen, 1:2-1:3 oranje, boven 1:3 rood (bijv. `SWR 1.50`)

De SWR-waarde wordt door Thetis broadcast via TCI tijdens elke TX-burst en is realtime zichtbaar voor alle verbonden clients.

### Thetis starten vanaf de client

Bovenaan het **Thetis-tabblad** staat de power-knop: kort drukken schakelt Thetis aan of uit, 2 seconden vasthouden sluit Thetis op de server-PC af. Draait Thetis nog niet, dan start de server hem op (het pad naar `Thetis.exe` stel je in de server-GUI in). Met hpsdr-rs (sinds v2.14.3) schakelt de knop de radio van hpsdr-rs aan of uit: vasthouden sluit niets af, en ook na lang vasthouden schakelt het loslaten. Zolang hpsdr-rs verbonden is, start de server geen Thetis.

Daarnaast staat **Thetis automatisch starten**. Staat dat vinkje aan, dan doet de client dat startsein zelf, **één keer per keer dat je de client opstart**, en alleen als de server meldt dat Thetis niet draait. Schakel je Thetis daarna bewust uit, dan blijft die uit: ook als de verbinding tussendoor wegvalt en terugkomt. Standaard staat het vinkje uit.

Op **Android** zit hetzelfde: de power-knop staat op het Radio-scherm en het vinkje **Thetis automatisch starten** staat er direct onder, met dezelfde regel van één keer per app-start.

> Draait Thetis niet, dan meldt de client dat als **"Thetis is niet opgestart"**. Draait Thetis wél maar staat zijn TCI-server uit, dan lees je **"Thetis TCI niet verbonden"**, dat los je in Thetis op via Setup → Network → TCI. Een aangesloten Yaesu-radio staat hier los van en blijft gewoon bedienbaar.

### TX-modulatiebandbreedte (v2.3.0)

In het **Thetis-tabblad** van de desktop-client stel je de **TX-modulatiebandbreedte** van de hoofdradio in. Twee opties:

- **Volg RX-bandbreedte (Follow RX):** de TX-modulatiefilter loopt 1-op-1 mee met het RX-filter. De handmatige velden worden dan uitgegrijsd. Het scherm toont de meelopende band, bijvoorbeeld `TX volgt RX: 0 .. 2800 Hz`.
- **Onafhankelijk:** zet zelf de onder- en bovengrens (Low/High) van de modulatie.

Het bereik is **0–8 kHz**. De TX-audio loopt op 16 kS/s, dus de modulatie kan tot 8 kHz; staat het RX-filter breder, dan wordt de TX-band op 8 kHz begrensd en meldt het scherm dat (`(RX breder, TX max 8 kHz)`). In de symmetrische modes (AM/SAM/DSB/FM) is het filter rond de draaggolf symmetrisch: sleep je in het spectrum één rand, dan beweegt de andere automatisch mee, net als in Thetis.

> **Tip:** tijdens zenden (PTT actief) worden mode-wijzigingen niet doorgegeven aan Thetis; de mode-knoppen zijn dan uitgegrijsd. Dat voorkomt een desync waarbij Thetis op de oude mode blijft staan terwijl de indicatie de nieuwe toont.

### Live buffers (v2.14.2)

Op het serverscherm van de desktopclient staat onder een uitklappijl **Buffers live**, en op de telefoon zit een knop
**Buffers** naast *Spectrum*. Daar zie je de buffers van de audioketen live, over de laatste 30 seconden: op de bovenste
regel de drie ontvangstbuffers (**RX 1 server**, **RX 2 netwerk**, **RX 3 afspelen**) en daaronder de drie zendbuffers
(**TX 1 client**, **TX 2 netwerk**, **TX 3 radio**). Zo is te zien waar audio blijft hangen of opraakt, bijvoorbeeld
tijdens een lange over. De server stuurt de buffers alleen zolang een scherm ze tekent; een oudere server stuurt ze niet,
en dat staat er dan.

### Spectrum en waterval

- **Zoom:** verstelbaar, geeft nauwkeuriger frequentieweergave
- **Pan:** verschuif het zichtbare spectrum links/rechts (0 = gecentreerd op VFO)
- **Referentieniveau:** verschuif het dB bereik omhoog/omlaag
- **Auto Ref:** automatische referentieniveau-aanpassing op basis van ruisvloer
- **Contrast:** waterval helderheid per band (wordt onthouden)
- **Opvullen:** hoe zichtbaar het vlak onder de spectrumlijn is, van 0 (alleen de lijn) tot 100 (een vol vlak), standaard 15. Elke kolom krijgt de kleur van zijn top. Eén waarde voor alle spectrumpanelen: pas je hem in één aan, dan volgen de andere (wordt onthouden)
- **FFT:** de frequentieresolutie van het spectrum en de waterval: Auto, of 32K tot en met 512K, afhankelijk van de DDC sample rate (groter geeft fijnere bins en een trager beeld). Het is één instelling per ontvanger voor elke client: de laatste client die een grootte kiest, het spectrum opent of opnieuw verbindt met het spectrum open, zet hem voor iedereen; de telefoon vraagt geen grootte en toont wat de server draait. Een client op Auto stuurt bij openen, opnieuw verbinden of terugkomen van een Yaesu niets en houdt wat de server draait; opnieuw Auto kiezen met het spectrum open zet de server terug (met het spectrum dicht gekozen, gaat Auto bij het openen niet mee). Een VRX-venster toont de grootte van zijn ontvanger en kan hem niet veranderen.
- **DDC sample rate (v2.0.0):** dropdown voor de IQ-bandbreedte van de DDC. Stock Thetis biedt 384 kHz; met de PA3GHM fork kan per RX gekozen worden uit 48, 96, 192, 384, 768 of 1536 kHz. Hogere rates tonen meer spectrum maar belasten netwerk en CPU zwaarder.

**Server-side CTUN auto-recenter (v2.0.0, met fork):** als de fork-extensie `auto_recenter_ex` actief is, herrekent de server zelf de DDC-center wanneer de VFO snel buiten de huidige DDC-zone gaat. Geen handmatige actie nodig: het spectrum-venster volgt de VFO automatisch.

#### TX spectrum override

Tijdens zenden (TX) wordt het spectrum automatisch aangepast voor goede weergave van het zendsignaal:
- **Referentieniveau:** wordt overschreven naar -30 dB
- **Bereik:** wordt overschreven naar 120 dB
- **Auto Ref:** wordt automatisch uitgeschakeld tijdens TX en de instelling wordt opgeslagen
- Na het loslaten van PTT worden de originele instellingen (inclusief Auto Ref) hersteld met een korte vertraging, zodat het spectrum stabiel terugkeert

### Popout vensters

De client ondersteunt een los venster per kanaal:
- **RX1 spectrum**: alleen RX1 spectrum + waterval met bediening
- **RX2 spectrum**: alleen RX2 spectrum + waterval met bediening
- **Joined**: RX1 en RX2 naast elkaar met gedeelde bediening
- **VRX1 / VRX2**: vanaf v2.5.0 heeft elke virtuele ontvanger een **eigen** venster (zie [Virtuele ontvangers](#virtuele-ontvangers-vrx-v220))
- **Yaesu 1 / Yaesu 2**: een bedieningsvenster per aangesloten Yaesu-radio

In popout vensters zijn beschikbaar:
- S-meter (bar of analoog naaldmeter: vanaf v2.5.0 **klik je op de meter zelf** om te wisselen, en de keuze wordt per kanaal onthouden)
- Alle band/mode/filter/NR/ANF bediening
- VFO A<>B wisselknop (links-onder bij analoge naaldmeter)

**Onafhankelijke audio en spectrum per kanaal (v2.5.0).** Elk kanaal (RX1, RX2, VRX1, VRX2, Yaesu 1/2) is een eigen abonnement: audio en spectrum/waterval worden onafhankelijk ingeschakeld. Een venster openen zet de data van dat kanaal aan, sluiten zet ze weer uit: zo verbruik je alleen netwerk en CPU voor de kanalen die je echt gebruikt.

**Vensterposities worden onthouden (v2.5.0).** Elk pop-out venster (inclusief de Yaesu-vensters) keert terug op de positie en grootte waar je het laatst stond.

### Vensters schikken (v2.5.0)

Met **Vensters schikken** orden je je open vensters over een raster op het scherm, in plaats van elk venster met de hand te verslepen. *(Sinds **v2.6.0** een matrix-plaatser.)* Klik op **Schik**, kies een **rasterformaat** (tot 12×12; **sinds v2.8.0 tot 18×18**) met de sleep-kiezer, selecteer een venster en **schilder** het in de cellen: één venster mag meerdere aangrenzende cellen beslaan en wordt dan over dat blok uitgerekt. **Sleep van de eerste naar de laatste cel om in één beweging een heel rechthoekig blok te vullen** (met live preview); een losse klik plaatst één cel, rechtsklik (of nogmaals klikken) wist. Ook het **hoofdvenster** kun je meeschikken, en het palet toont alle beschikbare vensters: een venster dat uit staat wordt bij *Toepassen* automatisch geopend. Bij **meerdere monitoren** heeft elk scherm zijn eigen raster.

Sinds **v2.6.0** zit dezelfde matrix-schikker ook in de **server-GUI** (knop *Schik* tijdens draaien) om de eigen apparaat-vensters van de server (tuner, Amplitec, SPE, RF2K-S, UltraBeam, rotor) te ordenen.

**UI-schaal (v2.8.0).** Naast de schikknop staat een **UI-schaal** van 50 % tot 150 %. Die
vergroot of verkleint alleen de *inhoud* van de vensters, niet hun plaats op het scherm: je
opgeslagen indeling blijft dus staan als je de schaal verandert. Op een scherm met veel
beeldpunten past er bij een kleinere schaal aanzienlijk meer op, en dat is ook precies waarom
het raster tot 18×18 gaat: bij 100 % zijn twaalf kolommen al breder dan een venster nodig
heeft. `Ctrl +` en `Ctrl -` doen hetzelfde en worden net zo goed onthouden. De schaal geldt
ook voor de losse vensters, want die delen dezelfde weergave.

**Hetzelfde in de server (v2.8.0).** De server-GUI heeft nu dezelfde drie dingen als de
client: de UI-schaal, het raster tot 18×18 en de vijf schikgeheugens. Ze komen uit gedeelde
code, dus ze werken er identiek: wat je in de ene leert, geldt in de andere.

**Schikgeheugen (v2.8.0).** Onder het raster staan vijf geheugens die een hele indeling vasthouden. **Bewaren** legt de huidige positie en afmeting van elk open venster in dat geheugen vast; **Terughalen** zet ze allemaal terug: een venster dat je intussen hebt gesloten gaat daarbij weer open. Geef een geheugen een naam (*Dag*, *Contest*, *Digitaal*) zodat je ze uit elkaar houdt. Er worden echte posities bewaard en niet het raster, dus een indeling die je daarna met de hand hebt bijgeschoven komt precies zo terug als je hem achterliet. Het raster dat je hebt geschilderd blijft nu ook na een herstart bewaard.


### VFO B / RX2

Volledige tweede ontvanger ondersteuning:
- Onafhankelijke frequentie, mode, filter, S-meter
- Eigen spectrum en waterval
- VFO Sync: VFO B volgt automatisch VFO A
- A<>B: wissel VFO A en B

**Radio's met één ontvanger (v2.5.0).** Heeft je Thetis-radio maar één ontvanger, zet dan **"Radio heeft tweede ontvanger (RX2)"** uit in de server-instellingen (standaard: aan). ThetisLink verbergt dan overal RX2 en VRX2 (geen lege tweede-ontvanger-chips of -vensters) zodat de UI klopt met de hardware. Is er helemaal geen Thetis geconfigureerd, dan worden geen van de RX1/RX2/VRX-chips getoond.

### Virtuele ontvangers (VRX, v2.2.0)

Naast de twee fysieke ontvangers (RX1/RX2) biedt ThetisLink vanaf v2.2.0 twee **virtuele ontvangers**: **VRX1** (gekoppeld aan RX1/VFO-A) en **VRX2** (gekoppeld aan RX2/VFO-B). Een VRX is een onafhankelijke ontvanger die uit de brede IQ-stroom van de DDC wordt "uitgesneden": je kunt er dus binnen de huidige DDC-bandbreedte vrij mee rondluisteren zonder de hoofd-VFO te verzetten. Handig om bijvoorbeeld een tweede station op dezelfde band te volgen terwijl je hoofdontvangst op zijn plek blijft.

**Aparte vensters (v2.5.0):** VRX1 en VRX2 openen elk in hun **eigen** pop-out venster, zodat je ze onafhankelijk kunt plaatsen: op verschillende delen van het scherm of op verschillende monitoren (zie [Vensters schikken](#vensters-schikken-v250)). Positie en grootte van elk venster worden onthouden. (Vóór v2.5.0 stonden beide samen in één gezamenlijk pop-out.)

**Per-VRX instellingen:**
- **Aan/uit** per VRX: een VRX verbruikt pas netwerk en CPU als je hem inschakelt.
- **Frequentie:** eigen luisterfrequentie, vrij instelbaar binnen de DDC-bandbreedte. Per DDC-positie wordt de laatst gekozen VRX-frequentie onthouden, zodat je bij terugkeren op dezelfde plek verder luistert. Schuift het DDC-midden een stukje op (bij het hercentreren) en ligt de VRX nog in beeld, dan blijft hij staan. Valt hij buiten het bereik waarin de server luistert, dan gaat hij naar de frequentie die hij daar eerder had, of anders naar de VFO. Dat geldt ook als een breder VRX-filter het bereik kleiner maakt.
- **Mode:** USB, LSB, AM, SAM of FM.
- **Filter:** eigen filterbreedte per VRX.
- **AGC (v2.13.1):** volgt de AGC-stand en AGC-T van zijn ontvanger in Thetis (RX1 voor VRX1, RX2 voor VRX2): een zwak signaal wordt zachter, zoals op die ontvanger, en Long en Slow houden de versterking vast na een piek.
- **Volume:** eigen mix-niveau; de VRX-audio wordt samen met RX1/RX2 (en een eventuele Yaesu) in de hoofdaudio gemengd.

**Spectrum, waterval en S-meter:** elke VRX heeft een eigen **hoge-resolutie spectrum + waterval** rond zijn luisterfrequentie en een eigen S-meter. Het spectrum hoort bij het VRX-venster: open je het venster met de vensterknop bij VRX1/VRX2 op het hoofdscherm, dan komt het spectrum mee, ingezoomd (met instelbare zoom, referentieniveau, bereik en waterval-contrast). Het kruisje sluit het venster en zet het spectrum uit; het geluid blijft.

**Smalle of brede audio:** de VRX-audio is Opus smalband (8 kHz) of breedband (16 kHz). Vanaf v2.3.0 kies je dit **per VRX** (NB/WB/Auto): zie [Per-VRX audiobandbreedte](#per-vrx-audiobandbreedte-v230) hieronder.

**Persistentie:** de VRX-instellingen (aan/uit, frequentie, mode en filter) worden bewaard en hersteld bij een nieuwe verbinding.

> **Hoe werkt een VRX precies?** Een geïllustreerde uitleg van de hele VRX-signaalketen (van radiogolf tot geluid) staat online: **[Hoe een VRX werkt](https://cjenschede.github.io/ThetisLink/VRX-uitleg.html)**.

### Synchrone AM (SAM) met carrier-PLL (v2.3.0)

In **SAM**-mode gebruikt een VRX vanaf v2.3.0 een echte synchrone AM-demodulator: een **fase-vergrendelde lus (PLL)** haakt aan op de draaggolf van het AM-station en demoduleert ten opzichte van die teruggewonnen draaggolf. Het resultaat is schonere AM dan de oude pseudo-SAM: ook als je een paar Hz naast de draaggolf staat verdwijnt de fluittoon (beat), en de ontvangst blijft stabiel door selectieve fading heen. De lus vangt de draaggolf binnen een bereik van ongeveer ±3 kHz.

**Auto-afstemmen op de draaggolf:** je kunt SAM laten **meelopen met de draaggolf**: de luisterfrequentie (en je VFO) schuift dan automatisch precies op de draaggolf en blijft die volgen, ook als de zender langzaam wegdrijft. Dit is een keuze per VRX; staat hij uit, dan blijft de frequentie staan waar je hem zet en trekt alleen de PLL de fase recht.

### Per-VRX audiobandbreedte (v2.3.0)

Elke VRX heeft vanaf v2.3.0 een **eigen audiobandbreedte-keuze**: **NB** (smalband, 8 kHz), **WB** (breedband, 16 kHz) of **Auto**. Dit staat los van de globale [RX-bandbreedte](#rx-bandbreedte-smalbreed-v220)-schakelaar, zodat je bijvoorbeeld VRX1 smal en VRX2 breed kunt zetten. In **Auto** schakelt de VRX vanzelf naar breedband zodra je het filter breder dan ongeveer 4 kHz opent, en weer terug naar smalband bij een smaller filter.

### RX-bandbreedte (smal/breed, v2.2.0)

Eén schakelaar in de client zet de **RX-audiobandbreedte** voor de Thetis-ontvanger, de VRX-kanalen én de aangesloten Yaesu-radio's tegelijk: smalband (8 kHz) of breedband (16 kHz). Dit geldt alleen voor ontvangst: de zend-audio blijft altijd breedband. De sample-rate van een WAV-opname schaalt automatisch mee met deze instelling.

### WebSDR/KiwiSDR (Desktop)

Ingebouwde WebView voor WebSDR en KiwiSDR ontvangst (Windows). Op macOS opent de WebSDR in Safari, dat ThetisLink
bedient met AppleScript (daarvoor moet in Safari onder Develop "Allow JavaScript from Apple Events" aan staan); op
Linux in de browser, zonder frequentiesynchronisatie en muten:
- Frequentie synchronisatie: WebSDR volgt de VFO
- Automatisch muten tijdens zenden
- Favorietenlijst met ster-icoon
- **Herlaad-knop (v2.4.0):** laadt de WebSDR-pagina snel opnieuw na een netwerk-onderbreking, zonder de client te herstarten

### MIDI Controller

Desktop en Android ondersteunen USB MIDI controllers:
- **Scan** knop zoekt beschikbare MIDI apparaten
- **Learn** modus: druk op een MIDI knop/slider, wijs een functie toe
- Beschikbare functies (een grote set): PTT (met LED), VFO tune (hoofd / RX2 / VRX / Yaesu), volumes en balans, drive, NR/ANF/NB/APF, AGC-mode + gain, mode, band, power, spectrum zoom/pan/ref-niveau/waterval-contrast, filter breder/smaller, VFO-lock, RIT/XIT toggle + offset, squelch toggle + niveau, CW-snelheid, Tune toggle + drive, mute, en per-Yaesu volume/RF-gain/mic-gain/PTT
- Encoder stappen: 1 Hz, 10 Hz, 100 Hz, 500 Hz, 1 kHz
- **MIDI PTT modus:** aparte PTT-modus voor MIDI, onafhankelijk van de spatiebalk PTT-modus

### Bedieningspanelen (v2.15.0)

ThetisLink bedient drie soorten USB-panelen met toetsen, knoppen en schermen: de **MasterHub** van Cooler Master (een basis met modules
zoals een toetsenblok, knoppen, een schuif, een draaiknop en een rol), de **Streonor S6 Mini** en de **Stream Dock N4
Pro**. Elke radiofunctie die MIDI heeft kan op een bediening. Er kunnen meerdere panelen tegelijk aan; elk heeft zijn
eigen lagen, groepen en schermen.

**Instellen (desktop).** Sluit het paneel aan en open het tabblad **MIDI**: onder **Bedieningspanelen** opent
**Paneeltekening** het paneel in een eigen venster, zoals het ligt, met wat elke bediening doet. Sleep een functie op een
bediening, of kies een functie en raak de bediening op het paneel aan. Een functie die niet bij de bediening past (een
stand op een toets bijvoorbeeld) wordt geweigerd, met de reden.

- **Lagen** maken van een toets een menu: een laagtoets opent een laag met andere functies, en een weg terug sluit hem.
- **Groepen** geven de knoppen andere functies zolang hun groepstoets aan staat.
- Een **Lagen carrousel** draait op een knop, de draaiknop of een rol door lagen; op de N4 Pro zet een **Veeg carrousel**
  meer plaatsen onder zijn vier knoppen door over de strook te vegen. **Carrousel toevoegen** en **Groep toevoegen** in
  het venster vragen één ding tegelijk en veranderen niets vóór **Klaar**.
- Toetsen en schermen tonen hun functie, de waarde of de stand. Eigen plaatjes gaan in een map `icons` naast de client,
  één `<functie>.png` per functie; een PNG of JPEG die je in het venster op een bediening laat vallen komt daar.
  Een toets kan omgekeerd getoond worden: grijs, met een eigen tekst (bijvoorbeeld MUTE).
- Een scherm kan de S-meter, het spectrum of de waterval van een ontvanger tonen.

Alles staat in `thetislink-surfaces.conf` naast de client.

**Op de telefoon.** Sluit het paneel aan via USB OTG. Importeer in de instellingen, onder **Bedieningspanelen (USB)**,
het `thetislink-surfaces.conf` van de desktop en als je wilt de map met plaatjes; daar stel je ook de afstemstap per
draaiklik in. Indelingen maak je op de desktop. Wat de app niet heeft (de VRX, het spectrum van RX2, de recorder) zegt
op de telefoon **Niet beschikbaar**.

**Op Linux** heeft een paneel lees- en schrijfrechten op zijn `/dev/hidraw`-apparaat nodig; de README in het
Linux-pakket geeft de udev-regel.

**PTT op een paneel.** Een PTT van een paneel laat los zodra het paneel, het venster, de verbinding of de
installatiewizard weggaat; een laagwissel laat hem aan. Een toets waarvan de apparatuur er niet is zegt **Niet
beschikbaar** en doet niets.

### Thema en UI-kleuren (v2.4.0)

De desktop-client heeft een **thema-keuze** in het Server-tabblad. Naast de standaardstijl zijn er voorgedefinieerde donkere varianten, plus een volledig instelbaar eigen thema:

- **Classic**: de oorspronkelijke ThetisLink-stijl.
- **Dark** / **Slate**: donkere varianten met minder helderheid, prettiger bij avondgebruik.
- **Custom**: kies zelf de kleuren. Met de kleurkiezers stel je in:
  - **Background**: de achtergrond van de vensters.
  - **Widgets**: de vulkleur van knoppen en velden.
  - **Text**: de tekstkleur.
  - **Slider knop**: de accentkleur van de schuifknoppen en hun rail.

Sinds **v2.13.0** staan taal, schaal en thema samen in de groep **Taal en weergave** van het Server-tabblad. Alle groepen in dat tabblad klappen open en dicht, en onthouden hoe je ze achterliet.

De keuze wordt bewaard in `thetislink-client.conf` en hersteld bij de volgende start. Het thema is puur cosmetisch: spectrum- en waterval-kleuren (het signaalniveau-palet) blijven ongewijzigd zodat signalen op elke achtergrond gelijk afleesbaar blijven.

### Taal (v2.5.0)

ThetisLink is meertalig: **Engels, Nederlands, Duits en Frans**. Op de **desktop** kies je de taal met een **taal-picker in het Server-tabblad** (onder *Relay connection*, boven *Theme*); de keuze wordt bewaard in `thetislink-client.conf`. Sinds **v2.10.0** neemt de client bij de **allereerste start** (zolang er nog geen `thetislink-client.conf` is) de **weergavetaal van Windows** over als hij die vertaald heeft, en anders **Engels**. Heb je al een conf-bestand, dan verandert er niets: jouw keuze blijft staan. De **Android**-app volgt automatisch de taal van je telefoon en valt terug op Engels als die op een andere taal staat. Ham-vaktermen, mode-namen (LSB, CW-L, …) en productnamen blijven bewust onvertaald.

Sinds **v2.6.0** is ook de **server-GUI** meertalig (EN/NL/DE/FR): kies de taal met de **taal-picker in het instellingenscherm** (onder *Thema*). Bij de **allereerste start** (zolang er nog geen `thetislink-server.conf` is) neemt de server de **weergavetaal van Windows** over als hij die vertaald heeft, en anders **Engels**. Daarna is jouw keuze in het instellingenscherm leidend; die staat in het conf-bestand en wordt niet meer overschreven. Het instellingenscherm en de apparaat-vensters (tuner, Amplitec, SPE, UltraBeam, rotor, macro-editor) zijn vertaald.

---

## Apparaten

### Amplitec 6/2 Antenne Schakelaar

Serieel USB verbinding (19200 baud). Trek je de USB-kabel eruit en steek je hem terug, of staat het apparaat uit als de server start, dan vindt de server het vanzelf weer (hij probeert elke 5 s); geen herstart nodig. Dat geldt voor dezelfde COM-poort: in een andere USB-aansluiting kan Windows het apparaat een ander nummer geven, en dan moet dat nummer in de instellingen en de server opnieuw gestart worden. Toont:
- Huidige schakelstand poort A en B
- 6 antenne posities met configureerbare labels
- Schakel knoppen per poort

Zolang de SDR-software zendt (PTT, MOX of TUNE, ook vanaf de radio-pc of een andere client), schakelt ThetisLink poort A en B niet om: de knoppen zijn dan grijs en de server weigert het. Dat spaart de schakelcontacten. Een Yaesu die zendt telt hiervoor niet mee, behalve de Yaesu op poort B (zie hieronder), en met de hand omschakelen op het voorpaneel blijft altijd werken. (v2.15.0)

**Poort B naar een Yaesu (v2.15.0).** In de server kiest **Aan B:** wat poort B bedient: RX2 (SDR), Yaesu 1 of Yaesu 2. Met een Yaesu op B wordt poort B niet omgeschakeld zolang die Yaesu zendt. Een StockCorner op de antenne van B wordt door die Yaesu op zijn eigen draaggolf getuned: druk op **SC Tune** in zijn venster, en daarna binnen 10 s op zijn PTT. Hij tunet in FM met het vermogen dat bij **Tune Yaesu:** in de server staat, en gaat daarna terug naar zijn mode en vermogen. Nog eens op **SC Tune** drukken terwijl hij tunet stopt het. Zolang een StockCorner tunet worden een nieuwe PTT en CW geweigerd.

> **Heb je ook een morsepeddel?** Die gebruikt hetzelfde soort bordje en pakt het
> **eerste** dat hij vindt, terwijl de tuners en de rotor op serienummer kiezen.
> Staan ze op één PC, lees dan de waarschuwing in de sectie "Morsesleutel: peddel
> op een MCP2221A".

### StockCorner JC-4s / JC-3s automatische tuners (multi-tuner via MCP2221A)

De server ondersteunt **tot zes fysieke tuners parallel**, elk via een eigen Adafruit MCP2221A USB-HID breakout. JC-4s en JC-3s hebben hetzelfde besturingsprotocol: het modellabel is alleen cosmetisch. Per tuner-slot stel je het bord-serienummer en (optioneel) de Amplitec-A-antennepositie in waarachter de tuner fysiek hangt; de server stuurt vervolgens automatisch de juiste tuner aan bij een Tune-actie.

**Hardware-koppeling (per tuner):**
- **GP2** → in serie met een gate-weerstand naar de gate (2N7000) of basis (MMBT3904) van een transistor; bij `HIGH` trekt de transistor de **grijze "start"-draad** van de JC-Control naar GND (mechanisch gelijk aan de start-knop indrukken).
- **GP1** → ADC-ingang op het middenpunt van een **1 MΩ + 1 MΩ 1:1 spanningsdeler** op de **gele "tune-status"-draad**. Tune-actief ≈ 0 V; in rust rond 5 V na het inschakelen en duidelijk lager na een tune die echt getuned heeft (rond 3,3 V bij een gemeten JC-4s; het niveau hangt af van de tuner en de bedrading); de hoge impedantie belast de JC-Control LED-keten niet noemenswaardig.
- **GND** → gemeenschappelijke massa met de JC-Control.
- Het volledige schema (inclusief 2N7000- en MMBT3904-varianten) staat in de technische referentie.

**Eerste keer instellen:**
1. Plug alle MCP2221A-borden in en open het **MCP2221A tuner bridges**-blok onderin het server status-paneel (klap uit met het driehoekje; de stand wordt onthouden tot de volgende keer).
2. Klik **Scan** onder "Detected MCP2221A boards": alle borden op de USB-bus worden opgelijst met hun pad en huidig serienummer.
3. Voor elk **anoniem** bord (leeg serienummer): vul een unieke naam in onder "Set serial:" (bijvoorbeeld `JC-4s loop` of `JC-3s vertical`) en klik **Program serial**. Het bord onthoudt de naam in EEPROM; klik nogmaals op **Scan** om de nieuwe naam te zien.
4. Voor elk tunerblok in het paneel (**Tuner 1**, **Tuner 2**, ...): kies onder "MCP serial:" het bord dat bij dat slot hoort en kies onder "Amplitec pos:" de antennepositie (1–6) waarachter de tuner fysiek zit. Beide acties triggeren een server-auto-restart zodat de bridge op het gekozen bord opent.

**Per-tuner status-rij toont:**
- Header: tuner-label + "Connected" / "Not connected" / "Error: …"
- **MCP serial** dropdown en **Amplitec pos** dropdown.
- **Live:** actuele spanning op de gele draad (V, na ×2 deler-correctie).
- **Threshold** schuif (0.5–4.5 V, default 2.25 V): de schakelgrens op de gele draad.
- **Hysteresis** schuif (0.1–2.0 V, default 0.50 V): doodband rondom de threshold om transient-ruis te onderdrukken.
- **Min press** (0–2000 ms, default 400 ms): de startknop blijft minstens zo lang ingedrukt, gerekend vanaf de druk, en nooit korter dan tot de tuner hem bevestigt. Direct na het inschakelen wil een JC-Control een druk van ongeveer een kwart seconde.
- **Min tune time** (0–10000 ms, default 0): hoe lang na de druk een terugkeer naar idle als einde van de tune mag tellen. Het stelt alleen uit, het beoordeelt niet.
- **Tuned below** (0–6,0 V, default 4,5 V): na een tune moet de gele draad onder dit niveau tot rust komen, anders telt de tune als mislukt. 0 = geen controle. Om hem voor je eigen tuner te kiezen: lees **Live** af direct na het inschakelen en na een tune die echt getuned heeft, en zet **Tuned below** daartussen; liggen ze niet duidelijk uit elkaar, zet dan 0. Elk van deze drie heeft naast de schuif een vakje voor een exacte waarde.
- **Edges:** de afgeleide grenzen (`active < … V`, `idle > … V`). Bij een onmogelijke combinatie (bijv. threshold 0.5 V + hysterese 2.0 V → active < 0 V) verschijnt een amber **clamped**-waarschuwing (met een waarschuwingsteken) met hover-tip die uitlegt dat de combinatie nooit zal triggeren: verlaag de hysterese of beweeg de threshold weg van de rand. Houd de active-edge onder het niveau waarop de draad na een tune rust: ligt hij erboven, dan wordt elke tune na een geslaagde geweigerd (stap 0 hieronder).

**Tune-volgorde (per tuner):**

0. Staat de gele draad vóór de druk al onder de active-edge (de tuner staat uit, dan leest hij bijna 0 V, of is bezig), dan gebeurt er niets: geen druk, geen draaggolf, status **Timeout**.
1. PA standby (SPE/RF2K) als één van beide in Operate staat.
2. GP2 HIGH (start asserted) en wacht tot de gele draad onder de active-edge zakt = tuner ACK.
3. GP2 LOW (start released) zodra de druk **Min press** heeft geduurd.
4. Thetis carrier ON (`ZZTU1;`).
5. Wacht tot de gele draad terug boven de idle-edge komt = tune compleet (niet eerder dan **Min tune time** na de druk).
6. Thetis carrier OFF (`ZZTU0;`), daarna 300 ms om de draad tot rust te laten komen: op of boven **Tuned below** heeft de tuner niet getuned (status **Timeout**), eronder is de tune OK.
7. PA terug naar Operate.

Een timeout treedt op als de tuner binnen 3 s na GP2 HIGH niet ACK't (status **Timeout**), als de tune-cyclus binnen 30 s niet compleet is, als de tuner niet getuned heeft (stap 6), of als hij niet klaar was (stap 0; telkens status **Timeout**). Een **Tune OK** gaat terug naar idle als de gele draad later weer op of boven **Tuned below** rust (bij **Tuned below** boven 0), zoals na het uit- en weer aanzetten van de tuner. **Abort** breekt de cyclus af en zet GP2 weer LOW. Eén ADC-poll is rate-limited tot 100 ms per bord; de tuner-thread checkt expliciet de sample-timestamp om dubbel-tellen van rate-limited cached samples te voorkomen.

**USB auto-reconnect:** zodra een bridge "Connected" is geweest en de verbinding daarna wegvalt (kabel los, slaap-modus, hub reset, …) probeert de tuner-thread elke 5 s zelfstandig opnieuw te openen. Een succesvolle reconnect reset de timer zodat een volgende drop direct opnieuw geprobeerd wordt: geen server-restart nodig.

**Op afstand instellen (v2.14.2).** Het tabblad **JC-Xs antennetuner(s)** in de desktopclient en de app toont per tuner
de live spanning van de gele draad en de vijf instellingen van het serverscherm: **Threshold**, **Hysteresis**,
**Min press**, **Min tune time** en **Tuned below** (in de Nederlandse client: Drempel, Hysterese, Min. druktijd,
Min. afstemtijd en Afgestemd onder), met dezelfde grenzen en uitleg. Een instelling die je in een client
verandert, wordt op de server toegepast en bewaard, net alsof je hem op het serverscherm zette. Tegen een oudere server
staan de waarden er niet.

> **Tune-knop zichtbaarheid:** De Tune-knop in het hoofdscherm is alleen zichtbaar wanneer er ten minste één Amplitec label naar een woord verwijst dat een tuner herkent (`JC-4s`, `JC4s`, `JC-3s`, `JC3s`, of `Tuner`). De routing naar het juiste fysieke tuner-slot gebeurt automatisch op basis van de actieve Amplitec-A positie: zie [Naamconventies](#naamconventies).

### Morsesleutel: peddel op een MCP2221A (v2.12.0)

Je kunt een echte peddel aan de **desktopclient** hangen en daarmee seinen: via
Thetis, of rechtstreeks via een aangesloten Yaesu. De client leest de peddel
zelf, maakt er tekens van, en stuurt de sleutelflanken met hun tijdstippen naar
de server; daar worden ze op het afgesproken moment afgespeeld.

**Wat je nodig hebt**

- Een **Adafruit MCP2221A**-breakout op de PC waar de desktopclient draait.
- Je peddel, aangesloten op de GP-pinnen van dat bordje:

  | pin | functie |
  |---|---|
  | GP0 | peddelcontact A (tip) |
  | GP1 | peddelcontact B (ring) |
  | GP2 | rechte sleutel |
  | GP3 | vrij |

  **De MCP2221A heeft geen interne pull-ups.** De weerstand is dus verplicht en
  niet optioneel. Per ingang:

  ```
  VDD --[10k]--+--[470R]-- GPx
               |      |
            contact [10nF]
               |      |
  GND ---------+------+
  ```

  - **10 kOhm** pull-up naar **dezelfde** voeding als de chip: niet naar 5 V bij
    een 3,3 V-chip. Rust is hoog, contact dicht is laag.
  - **470 Ohm** in serie: beschermt de pin tegen ESD van de peddelkabel en tegen
    een verkeerd aangesloten spanning.
  - **10 nF** naar massa: dempt HF die de kabel oppikt in een shack met een PA,
    en helpt tegen contactdender.

  Een pin die je niet bedraadt zweeft en volgt zijn buurman: gemeten, en daarom
  leest de keyer alleen de ingangen die je in de instellingen aanzet. Sluit je
  later een rechte sleutel op GP2 aan, zet die ingang dan ook aan; laat je hem
  uit staan, dan seint een zwevende GP2 mee met peddelcontact B.
- Wil je via een **Yaesu** seinen: niets extra's. De radio meldt zich met twee
  COM-poorten op dezelfde USB-kabel; de ene gebruikt ThetisLink al voor CAT, de
  andere wordt de sleutel. Je hoeft **geen** draad naar de KEY-ingang van de
  radio te leggen.

**Instellen** staat in de client onder de Morsesleutel-groep. Zet daar eerst de
ingang aan die je bedraad hebt: de peddel staat standaard aan, de rechte sleutel
standaard **uit**, want een niet-bedrade GP2 zou anders meeseinen. Verder:
snelheid, iambic
A of B, peddels omdraaien, rechte sleutel, de mithoortoon, en hoe lang de zender
na het laatste teken aan blijft. Met **Sleutel naar** kies je waar de sleutel
naartoe gaat: Thetis of een van de radio's.

**Wat de server doet bij een Yaesu**

- Hij zoekt de tweede poort van diezelfde radio zelf op; je stelt niets in.
- Bij de eerste keer seinen zet hij het menu **PC KEYING** op RTS en onthoudt
  wat er stond: menu `060` op de FT-991A, adres `020114` op de FTX-1. Bij het
  afsluiten zet hij het terug. Stond het al op RTS voordat de server begon, dan
  laat hij het met rust.
- Seinen wordt geweigerd als de radio uit staat, niet in CW staat, of nog bezig
  is zijn geheugens en tonen in te lezen. Je ziet dan **PTT geblokkeerd** op de
  knop van die radio, met de reden in het serverlog.
- Terwijl je seint wordt de PTT-knop van die radio rood en toont hij **CW**.
- Sluit je de server terwijl je seint, dan gaat de sleutellijn eerst laag en
  daarna het menu terug. De radio blijft dus niet zenden.

> **Let op als op dezelfde PC ook de server draait.** ThetisLink gebruikt het
> MCP2221A-bordje op drie plaatsen: voor deze peddel, voor de JC-4s/JC-3s-tuners
> en voor de G-1000DXC-rotor. De tuners en de rotor kiezen hun bordje **op
> serienummer**; de peddel opent het **eerste bordje dat hij tegenkomt** en zet
> GP0, GP1 en GP2 om naar ingang. Staan er op één PC dus meerdere
> MCP2221A-bordjes, dan kan de peddel het bordje van een tuner of de rotor
> pakken, en dan werkt die niet meer en leest de peddel niets. Deze combinatie
> is niet getest. Houd de peddel op een PC waar geen tuner- of rotorbordje zit,
> of haal het andere bordje eruit terwijl je seint.

### SPE Expert 1.3K-FA

Serieel USB verbinding. Trek je de USB-kabel eruit en steek je hem terug, of staat het apparaat uit als de server start, dan vindt de server het vanzelf weer (hij probeert elke 5 s); geen herstart nodig. Dat geldt voor dezelfde COM-poort: in een andere USB-aansluiting kan Windows het apparaat een ander nummer geven, en dan moet dat nummer in de instellingen en de server opnieuw gestart worden. Alleen een verloren poort wordt opnieuw geopend: een eindtrap die uit staat maar aan de USB hangt, houdt zijn poort, want het openen van de poort kan RTS bewegen en een RTS-puls zet de eindtrap aan. Toont:
- Vermogen, SWR, temperatuur
- Antenne selectie
- Operate/Standby status

### RF2K-S

TCP/IP verbinding (poort 8080). ThetisLink ondersteunt zowel de originele RF2K-S firmware als de aangepaste v190 firmware met uitgebreide drive control.

**Originele firmware (basisfunctionaliteit):**
- Band- en frequentie-uitlezing
- Operate/Standby schakelen
- Tuner bediening (mode, L/C waarden)
- Error status en antenne selectie
- Vermogen, SWR, temperatuur

**Aangepaste firmware (v190+), extra functionaliteit:**
- Drive vermogen uitlezen en aanpassen (increment/decrement)
- Drive configuratie per band en modulatietype (SSB/AM/Continuous)
- Debug telemetrie (bias spanning, PSU spanning, uptime)
- Controller versie met hardware revisie

ThetisLink detecteert automatisch welke firmware actief is. Met de originele firmware werkt alles behalve drive-bediening.

**Drive-tabel bewerken (v2.13.0):** met de aangepaste firmware tonen de desktop en de
telefoon de drive-tabel van de server. Wat je wijzigt gaat naar de server, die het naar
de RF2K-S schrijft; alleen de gewijzigde waarden worden verstuurd.

De RF2K-S kan gereset worden via de server UI wanneer dat nodig is.

### UltraBeam RCU-06

Serieel USB verbinding (19200 baud). Trek je de USB-kabel eruit en steek je hem terug, of staat het apparaat uit als de server start, dan vindt de server het vanzelf weer (hij probeert elke 5 s); geen herstart nodig. Dat geldt voor dezelfde COM-poort: in een andere USB-aansluiting kan Windows het apparaat een ander nummer geven, en dan moet dat nummer in de instellingen en de server opnieuw gestart worden. Functies:
- **Frequentie display** met band indicatie
- **Direction knoppen:** Normal, 180 graden, Bi-Dir
- **Frequentie stap knoppen:** -100, -50, -25, +25, +50, +100 kHz
- **Sync VFO:** stel de UltraBeam in op de huidige VFO frequentie (A of B, afhankelijk van Amplitec schakelstand)
- **Auto:** automatische frequentie-tracking van de actieve VFO
  - Minimale stap: 25 kHz (voorkomt overbelasting van de motoren)
  - VFO selectie wordt automatisch bepaald via de Amplitec (zie [Naamconventies](#naamconventies))
- **Band presets:** snelkeuze knoppen per band
- **Motor-indicatoren M1 / M2 (v2.0.0):** twee badges naast de voortgangsbalk die per motor aangeven of die op dat moment beweegt. Oranje = motor draait, grijs = motor stilstand. Bij een grote band-wissel (bv. 80m → 10m) zie je vaak even allebei oranje, en wanneer één motor zijn doelpositie eerder bereikt zie je die badge naar grijs gaan terwijl de andere nog door draait.
- **Motor voortgang:** gedeelde progressiebalk tijdens element-verplaatsing. De RCU-06 deelt slechts één voortgangswaarde voor beide motoren samen: exacte per-motor voortgang is niet via de controller beschikbaar.
- **Retract:** trek alle elementen in (met bevestiging)
- **Element weergave:** actuele element lengtes in mm

### Rotor backends

ThetisLink ondersteunt drie rotor-backends. Kies in het server-config-venster onder *Rotor → backend* welke je gebruikt; één tegelijk actief.

In het client-paneel (kompas, GoTo, Stop) is geen verschil zichtbaar: de keuze van backend bepaalt alleen hoe de server met de rotor-hardware praat.

#### EA7HG Visual Rotor

Directe UDP-verbinding met de EA7HG Visual Rotor software (Prosistel-protocol). Vul het adres van de Visual Rotor in (bv. `192.168.1.4:3010`); verder geen configuratie nodig.

> **Ook hier geldt:** heb je op dezelfde PC een morsepeddel, dan pakt die het
> eerste MCP2221A-bordje dat hij vindt. Zie de sectie "Morsesleutel: peddel op een
> MCP2221A".

#### Yaesu G-1000DXC via Adafruit MCP2221A (v2.1.0+)

Directe aansturing van de Yaesu G-1000DXC EXT CONTROL connector vanaf de ThetisLink-server PC via een Adafruit MCP2221A breakout (op 5 V gejumperd). Geen extra controller-PCB of derde-partij software nodig. Vervangt EA7HG voor wie liever ThetisLink in-process houdt.

**Hardware**

- Adafruit MCP2221A breakout (#4471) met de 3 V solder-jumper aan de onderkant doorgesneden en de 5 V pad gebrugd
- 2× BST82 (SOT-23) als low-side switches op pin 1 (R/CW) en pin 2 (L/CCW) van de Yaesu DIN-7
- 2× 100 kΩ gate-pulldown (voorkomt spontane rotatie tijdens USB-reset)
- 1× 1,8 kΩ + 1× 2,2 kΩ spanningsdeler op pin 4 (position-feedback) naar GP3 ADC; **niet** 1,8 kΩ + 10 kΩ, die clipt boven ~365° op rotors waar pin 4 boven 4,8 V uitkomt
- Optioneel: 10 µF condensator parallel aan de 2,2 kΩ tegen 100 Hz netvoedings-ripple
- 7-pin mini-DIN kabel naar de rotor

**Setup in ThetisLink-server**

1. Open de **MCP2221A** sectie in het Status-paneel.
2. Klik **Scan**: de Adafruit verschijnt als "Unprogrammed" board.
3. Kies *function = Rotor*, vul een naam in (bv. `rotor1`), klik **Add**. Het bord krijgt de USB-serial `rot_<naam>` geschreven naar zijn EEPROM.
4. Herstart de server zodat het bord opgepakt wordt.
5. Stel onder *Rotor → backend* in op **Yaesu G-1000DXC (MCP2221A)**.

**Kalibratie**

Voordat GoTo werkt moet de spanning-naar-graden mapping ingelezen worden:

1. Draai handmatig naar het CCW-eindpunt (mechanisch hard tegen de stop, 0°).
2. Klik **Park CCW (0°)** in de rotor-row.
3. Draai handmatig naar het CW-eindpunt (450° bij de G-1000DXC).
4. Klik **Park CW (450°)**.

De server slaat de twee spanningen op als `v_at_0deg` en `v_at_max_deg` in `thetislink-server.conf`. Bij hardware-wijziging (deler-verhouding) altijd opnieuw kalibreren.

**Configuratie per rotor**

- *max°*: fullscale van de rotor (default 450 voor G-1000DXC)
- *ramp*: soft-start / soft-stop snelheid in %/sec (1-200, default 50). Lager = traagheidsvriendelijker voor zware antennes; hoger = sneller reactief.
- *shortest route*: alleen zichtbaar als `max_deg > 360`. Bij aanvinken kiest een GoTo de kortste mechanische route via de overlap-zone (bv. huidig 350°, target 30° → CW via 390° i.p.v. CCW via 0°). Default uit zodat "ga naar 30°" letterlijk op 30° fysiek eindigt.

**Diagnostiek**

De rotor-row toont de live positie in hele graden, de mediaan pin-4 spanning, de laatste raw ADC sample en de peak-to-peak spread (ruis-indicator). Tijdens een GoTo zie je het soft-start ramp-omhoog en de soft-stop ramp-omlaag in de DAC-slider. Bij stilstand poll't de server op 1 Hz (60-sample mediaan); bij beweging op 30 Hz (10-sample mediaan).

**Test-knoppen + speed-slider**

De CW/CCW/Stop knoppen + DAC speed-slider in de rotor-row staan los van de GoTo-loop. Zodra je de slider beweegt of een test-knop indrukt schakelt de server naar *manual mode* en respecteert je instelling tot een client een nieuwe GoTo/Stop/CW/CCW commando stuurt.

#### PstRotator (XML/UDP)

PstRotator (yo3dmu) ondersteunt vrijwel alle merken rotor-hardware. Aanbevolen wanneer je geen EA7HG Visual Rotor gebruikt of een rotor wilt aansturen die niet rechtstreeks door ThetisLink wordt ondersteund.

**Vereisten**

- PstRotator (of variant zoals PstRotatorAZ voor azimuth-only) draait op een PC in hetzelfde LAN. Dat mag dezelfde PC zijn als de ThetisLink-server of een andere.

**Setup in ThetisLink-server** (Connecties → Rotor)

1. *Backend* = **PstRotator (XML/UDP)**.
2. *PstRotator host* = IP-adres van de PC waar PstRotator op draait.
3. *Poort* = `12000` (PstRotator default).
4. *Feedback poort (lokaal)* = `12001` (= PstRotator's listener-poort + 1).
5. *Heeft elevation* = alleen aan bij een AZ+ELE rotor (PstRotator); uit bij PstRotatorAZ.

**Setup in PstRotator**

1. *Communication → UDP Control Port…* → `12000`.
2. *Setup → UDP Control* aanvinken.
3. In de UDP-instellingen het **IP van de ThetisLink-server-PC** invullen. PstRotator stuurt z'n positie-feedback naar dit IP op poort 12001.

**Firewall**

- ThetisLink-server-PC: inbound UDP 12001 toestaan voor `ThetisLink-Server.exe`. Een app-toelating via Microsoft Defender Firewall (`Allow an app through firewall`) dekt dit automatisch.
- PstRotator-PC: inbound UDP 12000 toestaan voor `PstRotator.exe` of `PstRotatorAZ.exe`. PstRotator vraagt hier vaak zelf om bij eerste start.

**Bekende beperking: geen doel-lijn voor PstRotator-gestuurde GoTos.** Wanneer je een doel in PstRotator's eigen compass-cirkel klikt, ziet TL2 alleen de actuele positie-feedback (`AZ:nnn.n`) en niet het target. De doel-lijn in TL2's rotor-window wordt daarom niet getekend voor zo'n GoTo: alleen de naald loopt mee. Dit is een limiet van PstRotator's outgoing feedback-protocol, geen TL2-bug.

### Externe input: PstRotator of Log4OM rechtstreeks op de Adafruit-rotor (v2.1.1+)

Vanaf v2.1.1 luistert de server parallel aan de actieve rotor-backend op UDP+TCP poort `12001` (configureerbaar via `pstrotator_listen_enabled` / `pstrotator_listen_port` in `thetislink-server.conf`). Dat maakt het mogelijk om Log4OM of een externe PstRotator-instantie **direct de Adafruit-rotor** te laten besturen, zonder dat je de rotor-backend hoeft te switchen. De listener accepteert vier protocol-formaten (auto-detect per packet):

| Protocol | Goto-commando | Query | Bron |
|---|---|---|---|
| Yaesu GS-232A/B | `M<nnn>\r` | `C\r` → `+<nnn>\r` | Vrijwel alle ham-software |
| Prosistel binair (EA7HG) | `\x02AG<nnn>\r` of `AAG<nnn>\r` | `\x02A?\r` → `\x02A,?,<nnn>,<R\|B>\r` | PstRotator EA7HG-mode |
| PstRotator native XML | `<PST><AZIMUTH>nnn</AZIMUTH></PST>` | `<PST>AZ?</PST>` → `AZ:<nnn.n>\r` | PstRotator native, Log4OM |
| AZ-tekst | `AZ:nnn.n\r` | - | PstRotator UDP-output |

De TCP-pad is bidirectioneel: als een TL2-client (desktop, Android, of server-UI) zelf een nieuw target zet, pusht de listener `M<nnn>\r` of `\x02AG<nnn>\r` (afhankelijk van het gedetecteerde protocol) terug naar PstRotator. **Let op:** PstRotator's client-mode UI laat zo'n extern gestuurde target meestal niet visueel zien, dat is een beperking van het GS-232A/Prosistel protocol-ontwerp, niet van TL2.

#### Setup PstRotator → Adafruit rotor (zonder PstRotator als backend)

Wanneer je rotor-backend op **Yaesu G-1000DXC (Adafruit MCP2221A)** staat:

1. In TL2 server-UI: PstRotator listener aanvinken (default poort `12001`).
2. In PstRotator: kies een controller-type. **Aanbevolen: TCP-client** (Setup → "Start as TCP client") met host = TL2-IP en poort `12001`. Alternatief is een controller met UDP-output (EA7HG, GS-232A) op dezelfde poort.
3. PstRotator commandeert de Adafruit-rotor direct via de listener. Server-log toont `compass X° → mech Y°` voor elke klik.

#### Setup Log4OM → Adafruit rotor (PstRotator helemaal niet meer nodig)

Log4OM ondersteunt alleen PstRotator als rotor-protocol. Truc: laat Log4OM denken dat TL2 **PstRotator is**.

1. **PstRotator afsluiten** op de Win4OM-PC (volledig stoppen).
2. In **Log4OM → Settings → External Services → PstRotator** (of equivalent paneel):
   - **Host** = TL2-server IP (bijv. `192.168.1.2`): **wijzig van `localhost` / `127.0.0.1`**
   - **Port** = `12001` (TL2's PstRotator listener-poort)
3. Klaar: klik in Log4OM op een DX-spot, de Adafruit-rotor draait direct naar de berekende richting.

Log4OM stuurt voor elke spot een handvol PstRotator-XML packets (azimuth + callsign + naam + QTH + frequentie + mode + grid + comment + continent). TL2 verwerkt alleen de azimuth en negeert de metadata-tags stil. Geen tussenliggend programma nodig, geen UDP-simulator-drift, één configuratie-stap.

#### Beperkingen en bekende gedragsregels

- **Aan/uitzetten vereist server-restart.** De listener-threads worden alleen gespawned bij server-start. Toggle `pstrotator_listen_enabled` in de UI of het conf-bestand werkt pas na een herstart van de server. Stoppen is wel direct (server-stop sluit de poort binnen ~500 ms).
- **Manual rotate (`R\r` / `L\r` in GS-232A) wordt genegeerd.** De listener accepteert alleen target-gestuurde commando's. Continu draaien zonder eindpunt is een hardware-knop functie en moet via de rotor-UI van TL2 zelf gebeuren.
- **Stop-commando's wél doorgezet** (`S\r` in GS-232A, `\x02AR\r` / `AAR\r` / `AG999` in Prosistel, `<STOP>` in PstRotator-XML), die stoppen de rotor onmiddellijk via de actieve backend.

#### Diagnose

De RX-packet-log staat default op debug-level zodat de server-log niet vervuilt met de 2 Hz status-queries. Voor diagnose: start de server met `RUST_LOG=debug` voor de volledige RX-stream. Goto-events, connect/disconnect en parse-warnings blijven altijd op info-level zichtbaar.

---

## Yaesu FT-991A / FTX-1

ThetisLink kan een Yaesu FT-991A transceiver aansturen als tweede radio naast de radio van Thetis. De Yaesu wordt verbonden via een serieel USB COM-poort.

### Functies

- **Frequentie:** uitlezen en instellen van de huidige frequentie
- **Mode:** uitlezen en instellen (LSB, USB, CW, AM, FM, DATA-FM, DIG)
- **VFO A/B:** schakelen tussen VFO A en VFO B
- **Geheugenkanalen:** worden automatisch ingeladen bij het inschakelen van de Yaesu in de server. **(v2.8.0)** De server leest de kanalen **eenmalig uit bij het verbinden van de radio**; elke client wordt daarna bediend uit die kopie: voorheen liet elke client die verbond de radio opnieuw al zijn kanalen langslopen, wat een seconde of meer duurde en de CAT-lijn zolang bezet hield. Ook de **tonen per kanaal** worden daarbij meteen opgehaald, zodat een client ze direct compleet binnenkrijgt; de radio loopt daarvoor kort de kanalen met een tone-mode langs en keert terug naar waar hij stond. De lijst begint bij het opstarten **leeg** voor beide radio's: wat je ziet komt dus aantoonbaar van de radio en niet van een oud bestand; met **Bestand laden** haal je desgewenst alsnog een opgeslagen lijst binnen. Het gevolg van eenmalig uitlezen: een kanaal dat je **op de radio zelf** wijzigt, ziet ThetisLink pas na een druk op **Lees radio**, die altijd een verse lijst ophaalt. **Op de FTX-1 geldt dat niet voor de toon:** daar is de lijst leidend en de radio niet, dus een toon die je op het frontpaneel verzet wordt bij het uitlezen genegeerd zolang de lijst daar al een waarde heeft, en kort daarna zet ThetisLink de waarde uit de lijst weer op de radio, waarmee je wijziging op de set ongedaan is. Wil je een toon behouden die je op de radio zelf koos, zet hem dan ook in de lijst. Het serverlog meldt hoeveel uitgelezen tonen om deze reden zijn genegeerd. Kanalen met naam worden weergegeven in de UI. **De tabel (v2.8.0):** de kleur van een rij zegt waar de **radio** staat, niet welke rij je het laatst hebt aangeraakt. **Groen** = de radio staat nu op dit kanaal. **Oranje** = het kanaal dat je verliet toen je de frequentie verzette en in VFO belandde; klik erop om terug te komen. **Grijs** = de rest. Klikken mag op de hele rij, niet alleen op het nummer, en **dubbelklikken** opent de bewerkvelden (met **Sluiten** om ze weer dicht te doen). Edit + "Write radio" past frequentie, naam, mode, shift en tone-mode (aan/uit) per kanaal aan. **Tonen (v2.7.0):** op de FT-991A schrijft ThetisLink nu ook de CTCSS-toon én de DCS-code per kanaal, niet alleen "tone aan/uit". Met **Tonen uitlezen** haalt de server de tonen op van de kanalen die een tone-mode hebben; de radio loopt die kanalen daarvoor kort langs en keert daarna terug naar het kanaal waar hij stond (een lopende scan wordt gepauzeerd en hervat). **Voor de FTX-1 (v2.8.0):** die radio kan een toon niet *opslaan* in een geheugenkanaal via CAT (zijn `MW`-commando heeft wel een veld voor de toon-modus maar geen voor de toonfrequentie) dus een geheugen schrijven zet de toon van dat kanaal in de radio meteen terug op 100,0 Hz. ThetisLink bewaart de tonen daarom in zijn eigen lijst en **zet de juiste toon opnieuw telkens als de radio op een kanaal landt**; zenden via ThetisLink werkt daarmee gewoon. Weet wel wat daar niet onder valt: de radio **op zichzelf, zonder draaiende ThetisLink**, zendt op geschreven kanalen 100,0 Hz uit. Vanwege die prijs staat het *schrijven naar de radio* **standaard uit**. **Write radio** geeft je lijst dan nog steeds aan de server (de tonen erin worden per kanaal gezet en werken dus gewoon) maar er gaat niets de set in. Wijzig je een frequentie of naam, dan staat die dus alleen in de lijst van de server; wil je dat écht in de radio, zet dan het vinkje in de serverinstellingen (tabblad Yaesu) aan, waar de voorwaarde uitgelegd staat. Lezen mag altijd.  **Een geheugen schrijven kan wel, wissen niet:** er bestaat geen CAT-commando om een geheugenkanaal leeg te maken, dus dat kan alleen op de set zelf. Een rij uit de tabel verwijderen haalt hem alleen uit jouw lijst; het kanaal blijft in de radio staan zoals het was.  **Time-out timer (v2.8.0):** heeft de radio een TX-time-out ingesteld, dan laat ThetisLink de PTT net vóór die grens zelf los in plaats van te blijven zenden terwijl de set al gestopt is. De stand wordt bij het verbinden uit het EX-menu gelezen (991A 036, FTX-1 030112). De **FTX-1** meldt bovendien zijn werkelijke zendtoestand, zodat TL ook loslaat bij een storing of als je de PTT op de set zelf bedient; de FT-991A heeft die terugmelding niet, daar is de time-out timer het enige vangnet. **Verzet je de frequentie terwijl je op een geheugenkanaal staat (v2.5.0), dan kopieert ThetisLink het kanaal naar VFO-A (mode behouden) en volgt je nieuwe frequentie: je glijdt naadloos van geheugen naar VFO (991A + FTX-1).**
- **Menu editor:** Yaesu menu-instellingen uitlezen en wijzigen via de server UI **(v2.8.0)** De server leest de EX-instellingen **eenmalig uit bij het verbinden van de radio** en houdt ze bij; een client krijgt ze daarna direct uit die kopie in plaats van te wachten op een nieuwe scan. Dat scheelt vooral bij de FTX-1, waar het om 405 parameters gaat. Wijzig je een instelling via ThetisLink, dan wordt de kopie meteen bijgewerkt: geen nieuwe scan nodig. Met **Lees radio** haal je alsnog een verse scan op, bijvoorbeeld nadat je iets op de set zelf hebt verzet.
- **Audio:** de Yaesu USB audio wordt door de server gecaptured en via het AudioRx2 kanaal naar de client gestuurd, waar het gemixt wordt met het RX-signaal van Thetis
- **Auto-DFM tijdens TX (v2.0.0):** zie subsectie hieronder

### Kanaalknoppen en volume in het hoofdvenster (v2.7.0)

De knoppen boven in het hoofdvenster zijn hernoemd naar wat ze doen. Elk kanaal is
een blokje met de **kanaalnaam als kopje** en daaronder twee knoppen:

- **audio**: het geluid van dat kanaal aan of uit. Uit bespaart bandbreedte.
- **venster**: het venster van dat kanaal openen of sluiten.

Dat geldt voor alle zes kanalen: RX1, RX2, VRX1, VRX2 en beide Yaesu-radio's.
Voorheen was de kanaalnaam zélf de audioschakelaar, met daaronder `spec` bij RX/VRX
en `win` bij een Yaesu: twee namen voor hetzelfde ding.

Twee dingen zijn daarmee verdwenen of verplaatst:

- De aparte **VRX**-knop naast *Schik*, die beide VRX-vensters tegelijk omzette, is
  weg. Gebruik de `venster`-knop van VRX1 en VRX2.
- De **audioknop staat nu ook in elk kanaalvenster** zelf, naast het volume. Het is
  dezelfde schakelaar: omzetten in het venster of in het hoofdvenster maakt geen
  verschil.

**Het mastervolume regelt nu álle kanalen** (RX1, RX2, beide VRX'en en beide
Yaesu's) bovenop het eigen volume van elk kanaal. Tot v2.6.x werkte het alleen op
RX. Heb je één audiokanaal, dan heet de schuif gewoon *Volume*.

RX1 heeft daarnaast zijn eigen schuif gekregen in het **Radio-tabblad**, onder de
S-meter, met het opschrift **`VFO A:`**: de masterschuif verandert daardoor niet
meer van betekenis als je vensters open- of dichtklapt. Let op dat dit een ándere
regelaar is dan **`RX1 Vol:`** op het *Thetis*-tabblad: die stuurt het volume in
Thetis zelf aan, `VFO A:` is jouw aandeel in de mix.

### Auto-DFM PTT-toggle (FM ↔ DATA-FM)

Op de FT-991A werkt USB-mic-TX in stand FM niet: alleen DATA-FM accepteert USB-mic-audio. Voor remote-FM-werken zou je daarom de Yaesu permanent in DATA-FM moeten zetten, maar dan luister je ook in DATA-FM (geen squelch, andere filtering).

Vanaf v2.0.0 schakelt ThetisLink hier automatisch tussen:

- **PTT-press** in stand FM ('4'): server stuurt `MD0A;` (DATA-FM) → korte settle → `TX1;`. Yaesu zendt nu via USB-mic-audio.
- **PTT-release** na auto-DFM-cyclus: server stuurt `TX0;` → settle → `MD04;` (terug naar FM). RX-audio is weer normale FM.
- **Memory-mode:** als Yaesu in Memory-mode op een FM-kanaal staat, bewaart de server het kanaal-nummer bij PTT-on en herstelt het kanaal via `MC<nnn>;` na PTT-off, zodat je in Memory-mode blijft op het oorspronkelijke kanaal.

Auto-DFM is niet actief in DATA-FM ('A'), USB ('2'), FM-N ('B') of andere modes, die houden hun normale TX-pad.

Bekende beperkingen: mode-wijziging tijdens active TX kan de auto-restore verwarren; vermijd mode-knoppen drukken terwijl PTT actief is. Bij server-crash tijdens TX moet je handmatig terug naar FM (de server kan z'n tussenstaat niet automatisch herstellen).

### Als de USB naar een radio wegvalt (v2.11.0)

Een radio die zijn USB-verbinding verliest terwijl hij zendt, **blijft zenden**.
CAT-PTT is een grendel, geen hartslag: de radio houdt de laatste opdracht vast
en er is niemand meer om "stoppen" te zeggen. De audio loopt over diezelfde
kabel, dus vanaf dat moment hoort het tegenstation een kale draaggolf en geen
stem.

Wat ThetisLink dan doet:

- Het venster van die radio **blijft staan**: anders zou juist het scherm
  verdwijnen dat iets kan zeggen. De zendknop wordt donkerrood en zegt
  **USB KWIJT**. Dat blijft nog drie seconden staan nadat de kabel terug is, zodat
  een onderbreking van een seconde niet voorbijflitst.
- Komt de kabel terug, dan wordt de zender **alsnog uitgezet** en springt je
  PTT-knop los. Opnieuw zenden vraagt een nieuwe druk. Dat is met opzet: een
  radio die zijn eigen USB eraf gooit, zegt iets over de opstelling, en dat
  vanaf afstand zomaar hervatten is niet verstandig.
- Blijft de kabel weg tot voorbij de **TX-time-out van de radio zelf**, dan mag
  ThetisLink aannemen dat de radio uit zichzelf gestopt is, en laat hij de
  zender los.

**Staat die time-out in de radio uit, dan is die laatste rem er niet.** Dan kan
de radio echt blijven zenden tot iemand er naartoe loopt, en ThetisLink doet
niet alsof dat anders is. Zet hem aan als je op afstand werkt.

### SSB-zenden via USB-audio (v2.4.0)

Vanaf v2.4.0 kun je de Yaesu ook in **SSB (LSB/USB)** remote laten zenden met de USB-microfoonaudio: voorheen accepteerde de radio USB-mic-TX alleen in (DATA-)FM. De server kiest bij het zenden automatisch de juiste modulatiebron:

- **FT-991A:** bij PTT in SSB (LSB/USB) schakelt ThetisLink **SSB MIC SELECT = REAR** en **SSB PORT SELECT = USB** (EX106/EX109), zodat de USB-audio de zender moduleert; bij loslaten wordt de oorspronkelijke routing hersteld. (Voor AM geldt hetzelfde principe met de AM-menu's.)
- **FTX-1:** ThetisLink laat de **interne automatische modulatiebron** van de FTX-1 ongemoeid, die kiest de USB-audio zelf, dus er wordt géén menu-instelling geforceerd.
- **Let op:** de automatische DATA-omschakeling geldt alleen voor **FM → DATA-FM**, niet voor SSB. SSB blijft in de gewone SSB-mode en gebruikt de REAR/USB-routing hierboven.

De SSB-USB-routing wordt standaard **per PTT** toegepast en tussen overs teruggezet (in opt-out-modus presence-based hersteld). Bij het afsluiten van de server (het kruisje van het venster) gaat de radio terug naar zijn vaste MIC/DATA-basis. De TX-audio-uitgang wordt herhaald geopend tot het USB-CODEC-device vrij is.

### TX-audiobewerking: compressor + AGC (v2.4.0)

Voor de Yaesu-zendtak biedt de client (desktop én Android) een **spraakcompressor** en een **AGC-schakelaar**, naast de bestaande **TX-EQ**: allemaal **per radio** instelbaar. Zo geef je de USB-modulatie meer draagkracht zonder de Yaesu-instellingen zelf aan te passen.

### De zendketen: gain, EQ, compressor, AGC en begrenzer (v2.13.1)

Wat je zendt, gaat in de client in deze volgorde door de keten:

- **Yaesu:** TX-gain, EQ, compressor, AGC, begrenzer, Opus.
- **Thetis en hpsdr-rs:** TX-gain, AGC, begrenzer, Opus. EQ en compressor zitten niet in de keten
  van ThetisLink; die doet de radiosoftware zelf (Thetis en hpsdr-rs hebben ze allebei).

**De TX-gain** (bij een Yaesu heet de schuif **Mic-gain**) staat in dB, van -24 tot +30;
helemaal omlaag is uit. **Zo stel je het niveau in, in deze volgorde:**

1. Zet compressor en AGC uit en de TX-gain op **0 dB**.
2. **Desktop:** zet het opnameniveau van de microfoon in Windows (Geluid, Opnemen, Eigenschappen,
   Niveaus) zo dat de mic-balk bij gewoon praten pieken rond **-10 dB** toont. Hard praten vlak bij de
   microfoon mag de CLIP-lamp niet laten oplichten.
3. **Telefoon:** daar is geen Windows-niveau; draai alleen de TX-gain tot de mic-balk rond -10 dB
   piekt.
4. Zet daarna pas compressor of AGC aan.

De mic-balk en de CLIP-lamp tonen alleen iets terwijl je zendt: doe stap 2 en 3 met de PTT in, op een
dummyload of met weinig vermogen. Op de telefoon zet een voorinstelling de TX-gain bij een wissel van
headset of radio; bewaar de nieuwe stand daarom in de voorinstelling (zie *Profiel en voorinstelling dragen de keten*
hieronder).

Moet de TX-gain op de desktop ver van 0 dB af om op -10 dB te komen, dan staat het niveau in Windows
niet goed: veel lager (bijvoorbeeld -10 dB) betekent dat Windows te hoog staat, veel hoger dat het te
laag staat. Bijstellen met de TX-gain mag, maar gaat de CLIP-lamp aan, dan helpt de TX-gain niet (zie
hieronder). De marge van -10 dB is er om pieken in de encoder heel te houden. Met de AGC aan zet de schuif het niveau niet meer, want de
AGC trekt het gelijk, en een gainwissel geeft dan een dip van een paar seconden. Een opgeslagen
gain houdt zijn betekenis: met compressor en AGC uit klinkt een profiel zo hard als voorheen.

**De begrenzer** op -1 dB is de laatste stap vóór de encoder. Een harde piek wordt daar
vastgehouden in plaats van te clippen; de meter laat daardoor geen overdrive meer zien.

**De CLIP-lamp** naast de mic-meter (desktop en telefoon) gaat aan als de microfoon zelf al de
volle schaal haalt, vóór ThetisLink en vóór de TX-gain. Dan helpt de TX-gain niet. Op de desktop
staat het opnameniveau in Windows te hoog: zet het lager, tot ook hard praten vlak bij de microfoon de
lamp uit laat, en stel daarna de TX-gain opnieuw in volgens de stappen hierboven. Op de telefoon is er
geen opnameniveau om te verlagen: houd de microfoon verder van de mond, of gebruik een andere headset.

**Geavanceerde EQ (desktop, Yaesu).** Het vinkje **Geavanceerd** in het EQ-paneel vervangt de
vijf banden door twintig kanalen. Elk kanaal heeft een filter (piek, laag shelf, hoog shelf, low
cut, high cut of uit), een frequentie, een Q en een gain, en de responscurve staat erbij. Het
vinkje toont ook de compressortijden **Aanval** en **Loslaten**. **Vlak** zet alle kanalen terug
op de beginstand (pas bewaard na Opslaan). Elk profiel onthoudt of het vinkje aan staat. De EQ
rekent op de echte rate van de microfoon; op een microfoon van 16 kHz geldt de curve tot ongeveer
3 kHz. De telefoon heeft de vijf banden.

**Zendspectrum (desktop, Yaesu).** Onder het EQ-paneel toont **Zendspectrum** wat de Opus-encoder
krijgt: na gain, EQ, compressor, AGC en limiter, hetzelfde punt als de niveaumeter, op 16 kHz.
**Live** is één FFT van de laatste 128 ms (2048 punten, 7,8 Hz per bin), ongeveer 20 keer per
seconde terwijl je zendt; na het loslaten blijft hij staan op de laatste 128 ms, en dat is met een
rogerpiep aan die piep. **Laatste doorgang** is het gemiddelde spectrum van de hele laatste doorgang
(een rogerpiep niet, een afgespeelde WAV wel), en blijft staan na het loslaten; **Piekwaarde** is
het hoogste niveau per frequentie daarin. **EQ** tekent de respons van de EQ die klinkt, op een
eigen schaal rechts (vlak als de EQ uit staat). Een afgespeelde WAV gaat zonder EQ, compressor en
AGC de lucht in; over een WAV staat daarom "EQ: niet op een WAV" in plaats van de curve. Kies
**4 kHz** of **8 kHz** voor de as; **Log** (standaard aan) geeft een logaritmische frequentieas
vanaf 50 Hz, uit een lineaire vanaf 0 Hz. Trek aan de streep onder de grafiek om hem hoger of lager
te maken. Met de muis boven de grafiek zie je de frequentie en het niveau op die plek, en het niveau
van elke lijn daar, zoals hij getekend is. Niveaus zijn dBFS: een sinus op volle sterkte leest 0 dB.
Zend je met beide Yaesu's tegelijk, dan komt het geluid uit de keten van Yaesu 2 en staat het alleen
in diens spectrum. De kopie wordt alleen gemaakt zolang het spectrum op het scherm staat (een
gesloten venster of een ingeklapt EQ-paneel telt als dicht), en de zendketen wacht er nooit op. Het
vinkje uit maakt de grafiek leeg, en het venster of paneel weer openen na een seconde of langer
dicht ook.

**Profiel en voorinstelling dragen de keten.** Een Yaesu-EQ-profiel op de desktop bewaart de EQ,
de mic-gain, de compressor (met aanval en loslaten) en de AGC; een profiel kiezen zet ze allemaal.
Op de telefoon doet een voorinstelling hetzelfde met de vijf banden, de mic-gain, de compressor en
de AGC. Ze wordt geladen bij een headset-wissel, een radiowissel en als je haar kiest. Een wijziging
met de hand op de telefoon blijft dus tot de volgende van die drie; sla haar op in de
voorinstelling om haar te houden. Een profiel of voorinstelling van een eerdere versie heeft geen
keten: kiezen laat de huidige mic-gain en keten staan, en één keer opslaan neemt ze mee. Op de
telefoon klinkt een voorinstelling op een Bluetooth-headset anders dan op de eigen microfoon: op
8 kHz ligt de bovenste band op 3600 Hz.

### Clarifier (RIT/XIT) (v2.4.0)

Beide Yaesu-radio's hebben een **clarifier**: schakel RIT en/of XIT in, verstel de offset in stappen en wis 'm met één knop. Handig om zender en ontvanger los van elkaar iets te verschuiven zonder de VFO te verzetten. **Draai je aan de fysieke CLAR-knop op de 991A zelf (v2.5.0), dan volgt de client die offset ook**: de 991A meldt de offset niet los terug, dus ThetisLink leest hem uit het IF-statusbericht, óók in memory-mode.

### Yaesu op het hoofdscherm (v2.5.0)

Vanaf v2.5.0 heeft elke aangesloten Yaesu een **inschakelvinkje en een vensterknop op het hoofdscherm**, naast de RX/VRX-chips (alleen zichtbaar als de radio aanwezig is). Je hoeft dus niet meer via een menu een radio te openen: één klik schakelt hem in en opent zijn bedieningsvenster. Elke venstertitel luidt **"Yaesu 1: &lt;type&gt;"** / **"Yaesu 2: &lt;type&gt;"**, waarbij het type (991A / FTX1) van de server komt, zodat de twee radio's altijd correct benoemd zijn en een toekomstig derde model automatisch volgt.

### Audio en bediening gesplitst (v2.5.0)

Je kunt nu de **audio van een Yaesu dempen terwijl het bedieningsvenster live blijft**. De S-meter, CAT-status en alle bediening blijven bijwerken ook met de audio uit: handig om een radio in de gaten te houden (of te bedienen) zonder mee te luisteren, en zonder bandbreedte aan de audiostroom te verspillen. Audio en de bedienings-/statusstroom zijn aparte abonnementen op de server.

### Aan/stand-by (v2.5.0)

- **FT-991A:** het bedieningsvenster heeft een **Power**-knop die de radio tussen **aan en stand-by** schakelt (CAT `PS1;` / `PS0;`). In stand-by houdt de 991A zijn USB-verbinding in leven, zodat ThetisLink hem op afstand weer aan kan zetten.
- **FTX-1:** de FTX-1 blijft **niet** bereikbaar via USB als hij uit staat (de hele USB-verbinding valt weg), dus op afstand weer aanzetten kan niet. Zijn venster toont de power-status daarom **alleen als label**: geen remote aan/uit voor de FTX-1.

### TX-vermogen per band (v2.5.0)

De Yaesu **TX-vermogensslider** volgt nu het **werkelijke maximum per band** van de radio. Bij het verbinden leest de server de maximum-vermogensmenu's uit (HF / 50 / 144 / 430 MHz), en het sliderbereik past zich aan de band aan waar je op zit: zo kun je niet meer instellen dan de radio op die band toelaat, en blijft het volledige bruikbare bereik beschikbaar waar de radio dat wél toestaat. De radio bewaakt de grens zelf; ThetisLink toont alleen het juiste bereik.

### Hoog-SWR-alarm (v2.5.0)

Meldt een aangesloten Yaesu een **hoge SWR** tijdens het zenden, dan laat de client een korte, herhalende **waarschuwingstoon** horen (880 Hz, gemengd in de audio die je al hoort), zodat je een slechte aanpassing merkt ook als je niet op de meter let. De hoog-SWR-status komt van de radio's eigen **Hi-SWR-vlag** (FT-991A via `RI0`, FTX-1 via zijn `RI`-status): het geijkte trip-punt van de radio zelf, dus er is niets in te stellen. (Let op: de FT-991A zet zijn Hi-SWR-vlag pas bij een vrij hoge mismatch, rond 5:1, omdat daar de eigen bescherming van de radio ingrijpt.) De toon stopt vanzelf kort nadat de SWR is gezakt.

### Yaesu-bediening op Android (v2.4.0)

De Android-client heeft nu vrijwel dezelfde Yaesu-bediening als de desktop: een **radio 1 / radio 2-selector** (dual-radio), een volledig inklapbaar **DSP-paneel** (ATT/AGC/NB/NR/IPO/Contour/APF/Notch/Proc/AMC), **touch-frequentietuning** (grote tikbare digit-tuner + stapper), de interne **ATU** (Tune + ATU aan/uit) en de **clarifier**.

**Toevoegingen v2.5.0:** de **FT-991A aan/stand-by-knop** zit nu ook op Android (tik op de power-indicator om te wisselen tussen aan ↔ stand-by). En als er **geen Thetis is geconfigureerd**, opent het Radio-tabblad direct op de Yaesu: de "Yaesu actief"-schakelaar wordt dan een simpele **audio aan/uit**-schakelaar, net als op de desktop bij een Yaesu-only opstelling. De Yaesu **EQ-sliders zijn nu halve hoogte** voor een compacter paneel, en je kunt een **geheugenkanaal oproepen door erop te tikken** in de lijst. De **EQ-sliders en de geheugenkanalen-lijst zijn inklapbaar** achter een pijltje (zodat je ze niet per ongeluk verstelt bij het scrollen), en de app **sluit netjes af** wanneer je hem wegveegt.

### Databesparing op mobiel (v2.4.0)

Om mobiel dataverbruik te beperken stuurt de server geen Thetis-RX-audio meer naar clients die alleen een Yaesu beluisteren, en wordt Yaesu-data alleen gestreamd zolang het Yaesu-venster open/actief is (met een korte spectrum-grace bij hervatten). Zo betaal je op 4G/5G niet voor streams die je niet gebruikt.

### Melding: de radio zendt op zijn USB-lijnen (v2.13.0)

Sommige menu-instellingen laten de radio zenden als Windows RTS of DTR van de USB-poort
hoog zet, bijvoorbeeld bij het opstarten van de PC: op de FT-991A de menu's 047, 060,
071, 076 en 108, op de FTX-1 RPTT SELECT en PC KEYING. ThetisLink schakelt via CAT en
heeft die niet nodig. Staat er een zo, dan noemt de server het menu en wat je moet
kiezen: DAKY (FT-991A; 060 PC KEYING: OFF) of OFF (FTX-1).

### Zenden met een Yaesu (v2.13.0, 120 ms sinds v2.13.1)

De zendaudio van een Yaesu gaat sinds v2.13 door dezelfde jitterbuffer als die van
Thetis, wacht tot de radio werkelijk zendt, en speelt uit wat je zei voordat de radio
terug op ontvangst gaat. Elke zending begint met **120 ms voorsprong** in de geluidskaart
van de radio, zodat de eerste lettergreep niet wegvalt en korte haperingen op een
mobiel netwerk geen stilte geven. Dat is 120 ms extra vertraging op elke Yaesu-zending
(80 ms vóór 2.13.1).

### Ontvangstniveau per radio (v2.14.2)

De server zet het ontvangstniveau van elke Yaesu zelf, zodat de desktop, de telefoon, de niveaubalken en de opnames
allemaal hetzelfde horen. Op het serverscherm heeft elke radio een rij **Yaesu N ontvangstversterking** met een schuif in
dB, de knop **Niveau afstemmen** en **Standaard**. Stem de radio af op een station, laat een client naar die radio
luisteren en druk op **Niveau afstemmen**: de server luistert drie seconden en zet de versterking zo dat de pieken op
-10 dB uitkomen. Is er te weinig signaal of geen geluid, dan zegt de rij dat en verandert er niets. De waarde hoort bij de
server, omdat Windows en Linux dezelfde radio op een ander niveau leveren. Zie ook de installatiegids. Een client van voor
2.14.2 telt zijn eigen kleine correctie er nog bij op (ongeveer 6 dB voor een FT-991A, 2 dB voor een FTX-1).

### Configuratie

```
yaesu_port=COM5
yaesu_enabled=true
```

De Yaesu audio wordt automatisch afgespeeld op de client als het apparaat is ingeschakeld.

### Tweede radio (FT-991A + FTX-1, dual-radio, v2.2.0)

Vanaf v2.2.0 kan een **tweede Yaesu-radio** naast de eerste draaien als een **onafhankelijk kanaal** (slot 1). Beide radio's hebben hun eigen CAT-COM-poort, eigen USB-audio en hun eigen frequentie, mode, PTT en geheugenkanalen. Je kunt twee FT-991A's, twee FTX-1's of een mix gebruiken.

**Automatische modeldetectie:** bij het opstarten leest de server het radio-model uit via het CAT-commando `ID;`. De respons bepaalt het model:

| ID-respons | Model |
|---|---|
| `0670` | FT-991A |
| `0840` | FTX-1 |

Als het gedetecteerde model niet overeenkomt met het ingestelde slot, logt de server een waarschuwing (mogelijk zijn de twee USB-radio's verwisseld bij het enumereren). De server stuurt daarnaast een `RadioInfo`-bericht naar de clients, zodat dual-radio-bewuste clients de panelen met het juiste model labelen.

### FTX-1 software-squelch (v2.2.0)

De **hardware-squelch van de FTX-1 dempt zijn USB-audio niet**: op een FM-kanaal stroomt er dus continu ruis mee. ThetisLink heeft daarom een **server-side software-squelch** die de busy-status van de radio uitleest (CAT `RI`-respons) en de audio naar stilte laat uitfaden zodra de squelch dicht is.

- Werkt **alleen in de FM-familie** (FM, FM-N, DATA-FM). In SSB, CW, AM en data-modes heeft de busy-vlag geen zinvolle betekenis, dus daar wordt de audio altijd doorgelaten.
- De squelch-knop op de radio zelf is de drempel; de server volgt simpelweg of de radio "busy" meldt.
- De gate faadt zacht (met een korte hang-tijd) zodat snelle openen/sluiten geen geflutter geeft.

### FTX-1 WIRES-X (EX-menu)

De **WIRES-X EX-menu-velden** van de FTX-1 zijn toegevoegd aan de menu-editor, zodat je de WIRES-X-instellingen van de radio via de server-UI kunt uitlezen en wijzigen.

### Twee identieke "USB Audio CODEC"-apparaten onderscheiden (`#N`)

Twee Yaesu-radio's presenteren zich in Windows allebei als een apparaat met dezelfde naam ("USB Audio CODEC"). Om ze in de audio-apparaatkeuze uit elkaar te houden gebruik je een **`#N`-indexsuffix** achter de naam:

```
USB Audio CODEC      → het eerste apparaat met die naam
USB Audio CODEC#1    → idem (eerste match)
USB Audio CODEC#2    → het tweede apparaat met die naam
```

De server kiest het **N-de apparaat** dat op de naam matcht (`#2` = de tweede). Zonder suffix wordt het eerste matchende apparaat gebruikt. Het server-log toont per radio de gekozen apparaatnaam, zodat je kunt controleren welk CODEC aan welke radio hangt.

---

## Diversity ontvangst

ThetisLink ondersteunt diversity ontvangst via RX1 en RX2. Dit combineert twee antennes (bijvoorbeeld een radio met twee ontvangers op twee verschillende antenne-ingangen) voor verbeterde ontvangst.

### Gebruik

1. Schakel RX2 in via de client
2. Stel beide VFO's in op dezelfde frequentie (of gebruik VFO Sync)
3. De server stuurt onafhankelijke spectrum- en audiostreams voor RX1 en RX2
4. Gebruik de volume-regelaars om de balans tussen RX1 en RX2 in te stellen

Diversity werkt ook in combinatie met de popout vensters (Joined view) voor een overzichtelijke weergave van beide ontvangers.

### Auto-Null (Diversity)

Naast handmatige diversity-instelling biedt het Auto-Null-dropdown vier modes:

- **Fast / Slow:** een enkele-pass automatische null-zoektocht: Fast ruilt nauwkeurigheid voor snelheid, Slow is grondiger.

- **Smart:** voert een AVG sweep uit over 360° + 90° in stappen van 5° met settle-tijd per stap. Duurt circa 9 seconden. Betrouwbaar en nauwkeurig.
- **Ultra:** continue forward/backward sweep zonder settle-tijd, aanzienlijk sneller (circa 5 seconden). Geschikt als je snel een nulpunt wilt vinden.

Alle vier staan in de dropdown naast de **Auto Null** knop. Na afloop wordt het resultaat getoond in dB verbetering: groen betekent een goed nulpunt, oranje betekent weinig verschil met de uitgangssituatie.

**Live circle-broadcast (v2.0.0, met fork):** tijdens een Smart of Ultra sweep zendt de PA3GHM fork de actuele phase/gain-positie realtime mee. De client toont de huidige meting als bewegende stip op de circle-plot, zodat je live ziet hoe het algoritme door het zoekgebied gaat. Dit werkt ook als de sweep door een andere client gestart is: alle verbonden clients zien dezelfde live-trace.

Op Android is er een **Smart Null** knop die het resultaat in dB toont na afloop.

---

### Audio opname en afspelen

De client heeft een ingebouwde audio recorder en speler:

- **Record** knop in de Server tab met per-kanaal checkboxes: **RX1**, **RX2**, **Yaesu 1**, **Yaesu 2**, **VRX1** en **VRX2** (v2.4.0); elk vakje verschijnt alleen als dat kanaal beschikbaar is. Selecteer welke kanalen je wilt opnemen. Staat de audio van een kanaal uit, dan is zijn vakje grijs en wordt het niet opgenomen; het vinkje blijft staan en telt weer mee zodra de audio aan is (v2.15.0)
- Opnames worden opgeslagen als WAV bestanden (mono) naast de client executable, met een timestamp in de bestandsnaam. De sample-rate volgt de [RX-bandbreedte](#rx-bandbreedte-smalbreed-v220)-instelling: 8 kHz (smal) of 16 kHz (breed)
- Een opname van een Yaesu heeft het niveau van het kanaal zelf, los van de volumeschuif. Sinds 2.14.2 zet de server dat niveau (zie [Ontvangstniveau per radio](#ontvangstniveau-per-radio-v2142)); tegen een oudere server krijgt de opname dezelfde ontvangstcorrectie als de luidspreker, en hoe groot die is hangt af van of de radio's zijn ingesteld volgens de installatiegids (2.13.1)
- **Play** knop speelt de laatste opname af:
  - **Zonder PTT:** het opgenomen geluid wordt via de speakers afgespeeld, gemixt met de ontvangst-audio
  - **Met PTT ingedrukt:** de opname vervangt de microfoon (TX inject): handig om je eigen modulatie te testen of een CQ-bericht te herhalen
- **Stop** knop breekt het afspelen af. Aan het einde van de opname stopt het automatisch.
- **Play volume**-schuif (0–2×) naast Play/Stop regelt het niveau van een opname die naar de zender gaat (v2.4.2).
- Bij TX-inject gaat de opname **schoon op lijnniveau** naar buiten: de microfoon-verwerkingsketen (5-bands EQ, compressor, AGC en de mic-gain-boost) wordt omzeild, zodat een opname die al op lijnniveau staat niet meer overgemoduleerd wordt. Voor de hoofdradio wordt de zend-**TX-EQ van Thetis tijdelijk omzeild en daarna exact op de vorige stand hersteld**; bij een Yaesu wordt de mic-EQ op dezelfde manier overgeslagen (v2.4.2).
- Terwijl een opname wordt uitgezonden toont de audio-niveaubalk het **uitgezonden niveau**, niet de (gemute) microfoon (v2.4.2).

---

### Spectrum en waterval kleuren

Het spectrum en de waterval gebruiken een signaalniveau-afhankelijke kleurschaal:

- **Blauw** (zwak signaal) → **cyaan** → **geel** → **rood** → **wit** (sterk signaal)
- Zowel de spectrumlijn als de waterval gebruiken dezelfde kleurschaal
- De kleuren zijn identiek op desktop en Android

---

### Remote beheer

In de Server tab zit een **Remote Reboot / Shutdown** knop waarmee je de **Windows-PC waarop de server draait** op afstand kunt herstarten of afsluiten.

Let op dat dit over de PC zelf gaat, en niet over de ThetisLink Server of Thetis: de machine gaat werkelijk uit of opnieuw aan, en je verbinding valt weg.

- Na het klikken kies je tussen **herstart** of **afsluiten**
- **Afsluiten** werkt zonder voorbereiding
- **Herstart** vereist een eenmalig aan te maken Windows-taak `ThetisLinkReboot` op de server-PC (zie Installatie.md voor de configuratie). Ontbreekt die taak, dan gebeurt er bij een druk op de knop niets en verschijnt er geen foutmelding
- Zet de PC alleen uit als je er ook fysiek weer bij kunt: ThetisLink kan een uitgeschakelde PC niet op afstand weer aanzetten

---

### Audio modus (Mono/BIN/Split)

In de RX1 sectie zit een dropdown voor de audio-modus:

- **Mono:** RX1 en RX2 audio worden gemixt op beide oren (standaard)
- **BIN:** RX1 binaural audio op links en rechts + RX2 (vereist dat Thetis in BIN-modus staat)
- **Split:** RX1 op het linkeroor, RX2 op het rechteroor, met onafhankelijke volume-regelaars per kanaal

---

## DX Cluster

ThetisLink verbindt direct met een DX cluster server (telnet). Spots worden:
- Op het spectrum weergegeven als gekleurde stippellijnen met callsign labels
- Gefilterd op de band van VFO A en VFO B
- Automatisch verwijderd na de ingestelde verlooptijd

**Spot kleuren per mode:**
- CW: geel
- SSB/Phone: groen
- FT8/FT4/Digital: cyaan
- Overig: wit

Spots worden ook naar Thetis doorgestuurd via TCI `SPOT:` commando, zodat ze ook op het Thetis panorama verschijnen.

**Click-to-tune (v2.0.0):** klik op een spot-label op het spectrum (15-pixel snap-zone) om VFO direct naar de spot-frequentie te tunen. De snap-zone houdt rekening met label-overlap: clicks dichter bij een ander label gaan naar dat label. Als je buiten de snap-zone klikt valt het terug op normale click-to-tune (afgerond op 1 kHz).

---

## Macro's

De server ondersteunt 24 programmeerbare macro knoppen in 2 rijen:
- **Rij 1:** F1 t/m F12 (typisch VFO A presets)
- **Rij 2:** ^F1 t/m ^F12 (typisch VFO B presets)

### Macro acties

Elke macro kan een reeks acties bevatten:
- **CAT commando:** bijv. `ZZFA00014292000;` (stel VFO A in op 14.292 MHz)
- **Delay:** bijv. `delay:200` (wacht 200ms)
- **Tune:** start de tuner die bij de actieve Amplitec-A positie hoort (één of meer fysieke tuners; zie [StockCorner JC-4s / JC-3s automatische tuners](#stockcorner-jc-4s--jc-3s-automatische-tuners-multi-tuner-via-mcp2221a))

### Macro configuratie

Macro's worden opgeslagen in `thetislink-macros.conf`:
```
macro_0_label=20m 14292
macro_0=ZZFA00014292000; ZZMD01;
```

### Veelgebruikte CAT commando's

| Commando | Beschrijving |
|---|---|
| `ZZFA00014292000;` | VFO A naar 14.292 MHz |
| `ZZFB00007073000;` | VFO B naar 7.073 MHz |
| `ZZMD00;` | VFO A mode naar CW |
| `ZZMD01;` | VFO A mode naar LSB |
| `ZZME00;` | VFO B mode naar CW |
| `ZZME01;` | VFO B mode naar LSB |

> **Let op:** Gebruik `ZZFA`/`ZZMD` voor VFO A en `ZZFB`/`ZZME` voor VFO B. Een veelgemaakte fout is ZZMD gebruiken in VFO B macro's: dit wijzigt dan de mode van VFO A!

---

## Naamconventies

ThetisLink gebruikt de Amplitec antenne label namen voor automatische integraties tussen apparaten. Als de labelnamen niet kloppen gaat er niets stuk, maar werken bepaalde automatische functies niet.

### UltraBeam integratie

De Amplitec label voor de UltraBeam antenne-uitgang moet een van deze woorden bevatten (niet hoofdlettergevoelig):
- `UltraBeam`
- `Ultra Beam`
- `UB`

**Wat dit oplevert:**
- De **Sync VFO** knop en **Auto** tracking in het UltraBeam panel kiezen automatisch de juiste VFO:
  - Als Amplitec poort **B** op de UltraBeam positie staat -> volgt **VFO B**
  - Als Amplitec poort **A** op de UltraBeam positie staat -> volgt **VFO A**
  - Geen match -> default **VFO A**

### JC-4s / JC-3s tuner integratie (multi-tuner)

De Amplitec label voor elke tuner-uitgang moet één van deze woorden bevatten (hoofdletter-ongevoelig):
- `JC-4s`
- `JC4s`
- `JC-3s`
- `JC3s`
- `Tuner`

**Wat dit oplevert:**
- De **Tune** knop in het hoofdscherm is alleen zichtbaar als ten minste één Amplitec label een van deze woorden bevat.
- Wanneer de Amplitec-A naar een positie wordt geschakeld die in het server status-paneel aan een fysiek tuner-slot gekoppeld is (zie [tuner-blok](#stockcorner-jc-4s--jc-3s-automatische-tuners-multi-tuner-via-mcp2221a)), routeert de server een Tune-actie automatisch naar de juiste fysieke tuner: de andere tuner blijft idle.

**Voorbeeld configuratie (twee tuners):**
```
amplitec_label1=JC-4s loop
amplitec_label2=JC-3s vertical
amplitec_label3=Dipole
amplitec_label4=Beverage
amplitec_label5=DummyLoad
amplitec_label6=UltraBeam
```

In dit voorbeeld:
- Positie 1 = JC-4s loop → in het server status-paneel toegewezen aan **Tuner 1**, MCP serial `JC-4s loop`.
- Positie 2 = JC-3s vertical → toegewezen aan **Tuner 2**, MCP serial `JC-3s vertical`.
- Positie 6 = UltraBeam → Sync VFO / Auto tracking voor de UltraBeam (zie [UltraBeam integratie](#ultrabeam-integratie)).

Een Tune-druk bij Amplitec-A op positie 1 start fysiek Tuner 1; positie 2 start Tuner 2. Alleen één van beide draait tegelijk: de PA-orchestration en RF-carrier worden door de actieve tuner gecoördineerd.

---

## Probleemoplossing

Voor verbindings- en installatieproblemen (server start niet, client kan niet verbinden, firewall, COM-poorten, wachtwoord en 2FA), zie `Installatie.md`.

### Audio hakkelt

Hoge loss% (zichtbaar onderaan de client) duidt op een netwerkprobleem. Probeer een bedrade verbinding in plaats van WiFi. Op mobiel (4G/5G) past de jitter buffer zich automatisch aan, maar bij hoge packet loss blijft audio haperen.

### BT headset niet herkend (Android)

Koppel de headset opnieuw via Android Bluetooth-instellingen en herstart de ThetisLink app.

### UltraBeam timeout bij snel stappen

De UltraBeam RCU-06 heeft een beperkte serieel commando snelheid. Bij snel achter elkaar drukken op stap-knoppen worden tussenliggende commando's overgeslagen en alleen het laatste verzonden. Dit is normaal gedrag en voorkomt overbelasting.

### Spectrum en waterval lopen niet synchroon

Als het spectrum (lijn) en de waterval niet synchroon lopen bij het pannen, herstart de client en controleer dat server en client beide op de actuele versie draaien.

---

## Versiegeschiedenis

| Versie | Hoogtepunten |
|---|---|
| **2.15.0** | **Bedieningspanelen op de desktop en de telefoon, en de automatische StockCorner-tuner met een Yaesu op de Amplitec.** Een MasterHub, een Streonor S6 Mini of een Stream Dock N4 Pro bedient ThetisLink vanuit de desktopclient en vanuit de app via USB OTG (zie *Bedieningspanelen*). Amplitec-poort B kan naar een Yaesu, die dan de StockCorner op die antenne automatisch tunet, op zijn eigen draaggolf. Op Linux sluit een stop van het systeem het venster van de server, en dat laat de PTT los en zet de radio's terug. Werkt met 2.14.3, 2.14.2, 2.14.1, 2.14.0, 2.13.1 en 2.13.2, in beide richtingen. |
| **2.14.3** | **Aan/uit met hpsdr-rs, een stevigere relay, en de beveiligingsupdates van de afhankelijkheden.** Aan/uit werkt met hpsdr-rs, en afsluiten is een eigen bediening (**Shutdown**) die hpsdr-rs niet aanneemt. Een lang probleemrapport van de server komt heel aan. De relay en de chat stellen grenzen voordat een station zich aanmeldt, en de relay stopt als zijn stationsregister niet opent. Afhankelijkheden met een gepubliceerde kwetsbaarheid zijn bijgewerkt (zie Security in de changelog). Een programma van 2.14.3 praat met een van 2.14.2, 2.14.1, 2.14.0, 2.13.1 en 2.13.2. |
| **2.14.2** | **hpsdr-rs bij zijn eigen naam, de live buffers, de tuners vanaf een client, en de chatteller per station.** De server herkent hpsdr-rs, elk scherm noemt het hpsdr, wat het niet aanneemt is grijs, en zenden erdoor hapert niet meer aan het begin van een over (130 ms voorraad). De zend- en ontvangstbuffers live op de desktop en de telefoon. De JC-4s/JC-3s-tuners met live spanning en vijf instellingen vanaf een client. De server zet het ontvangstniveau van elke Yaesu, met een knop die het niveau afstemt. De chatteller per station, op elke client hetzelfde en meteen na het starten. De telefoon stuurt bij een melding ook de log van de server mee, en elke client vraagt eerst als die ontbreekt. Op Windows vindt de server een COM-poort met een nieuw nummer terug. Werkt in beide richtingen met 2.14.1, 2.14.0, 2.13.1 en 2.13.2; stock Thetis v2.10.3.15 volstaat, de fork PA3GHM TL2-18 blijft gelden. |
| **2.14.1** | **ThetisLink voor Linux als download, voor een pc en voor een Raspberry Pi.** De server en de desktopclient komen als kant-en-klaar pakket voor x86_64 en voor 64-bit ARM (glibc 2.35 of nieuwer), naast de ZIP; geen bouwgereedschap nodig. Een SPE-versterker aan een Linux-server gaat aan. Niets veranderd op de draad; werkt met 2.14.0, 2.13.1 en 2.13.2. |
| **2.14.0** | **Een TUNE die met zijn client uitgaat, het volume op de schaal van Thetis, en ThetisLink op Linux.** Een TUNE die je vanaf een client start, gaat uit als die client weggaat; de TUNE-knop toont op desktop en telefoon wat Thetis doet. Het volume is de stand van Thetis: 50 % in de client is 50 in Thetis, en elk scherm volgt ook 0 %. Op de telefoon gaat een schuif na het loslaten terug naar wat de radio of de PA vasthoudt. Een Yaesu die na de server aangaat, hapert niet meer. De server en de desktopclient zijn op Linux te bouwen; de server werkt daar samen met hpsdr-rs, beide nog in ontwikkeling (zie de installatiehandleiding). Werkt met 2.13.1 en 2.13.2 in beide richtingen. |
| **2.13.2** | **Het zendspectrum van een Yaesu, een tuner die zegt dat hij niet tunede, en seriële apparaten die terugkomen.** De desktopclient toont in de EQ-sectie van een Yaesu het zendspectrum: wat de encoder werkelijk verstuurt, live en als gemiddelde van de laatste doorgang, met de EQ-curve erover. Een StockCorner-tuner op een MCP2221A doet de eerste tune na het inschakelen goed, meldt een tune die niet tunede als mislukt (**Tuned below**, standaard 4,5 V, 0 = uit) en wordt niet ingedrukt als hij uit staat. De UltraBeam en de SPE Expert komen vanzelf terug na een opnieuw ingestoken USB-kabel, of als ze na de server worden aangezet. Werkt met 2.13.1, in beide richtingen. |
| **2.13.1** | **Een rechtstreekse verbinding overleeft de relay, de zendgain staat in dB, en Windows heeft niets extra nodig.** Een verbinding die via de relay gevonden is en rechtstreeks loopt (D+R, L+R) loopt door als de relay wegvalt; de R wordt rood. Een Yaesu zendt met 120 ms voorsprong (was 80 ms). Geen Visual C++ Redistributable meer nodig. Eén server per pc; de server meldt zich pas bij de relay als hij zijn poort heeft. De server bewaart de log van de vorige run, en een probleemmelding neemt die mee. De zendgain staat in dB voorin de keten, met een begrenzer op -1 dB; een Yaesu-EQ-profiel of telefoonvoorinstelling draagt de mic-gain, compressor en AGC; een geavanceerde EQ met twintig kanalen op de desktop; een CLIP-lamp. Een Yaesu-opname krijgt de ontvangstcorrectie ook; een serverinstelling voor Yaesu-ontvangstniveaus ingesteld volgens de installatiegids (radio's en instelling pas als de server en elke client 2.13.1 zijn). De PDF-handleidingen zijn terug. Eén spectrumpaneel voor elk venster, een VRX-AGC die zijn ontvanger volgt, een veld Opvullen, een fijnere pan en VRX-breedte bij hoge zoom, en de FFT-grootte alleen van een client die kijkt (tot 512K). Werkt in beide richtingen met 2.13.0; stock Thetis v2.10.3.15 volstaat, de fork PA3GHM TL2-18 blijft gelden. |
| **2.13.0** | **Eén versleutelde verbinding, thuis en onderweg.** Alles loopt over één QUIC-verbinding, rechtstreeks of via de relay, en de verbinding zoekt zelf de kortste weg (L, D, R, D+R, L+R). Een netwerk dat UDP blokkeert verbindt via een noodroute over TCP. Na een netwerkwissel verbindt de app meteen opnieuw. De wachtwoordcontrole werkt beide kanten op. Een Yaesu zendt met dezelfde buffer en timing als Thetis, met 80 ms voorsprong. **Werk server, desktop en app tegelijk bij**: een programma van 2.12 verbindt niet met 2.13. Stock Thetis v2.10.3.15 volstaat; de fork PA3GHM TL2-18 komt tegelijk uit. |
| **2.12.0** | **Een echte peddel, en hij sleutelt de radio zelf.** Zie `CHANGELOG.md`. |
| **2.11.0** | **Eén microfoon kan meerdere zenders bereiken, en een kabel die losraakt laat geen draaggolf meer achter.** Zie `CHANGELOG.md`. |
| **2.10.0** | **Een eerste start op de server claimt niets, en twee radio's blijven uit elkaar.** Zolang er nog geen conf-bestand is start de server **kaal**: alle apparaten uit, de tweede ontvanger uit, geen venster dat vanzelf opengaat; je zet aan wat je hebt in plaats van uit te zetten wat je niet hebt. De **taal** volgt daarbij de weergavetaal van Windows als ThetisLink die heeft (NL/DE/FR), en anders Engels; staat er al een conf-bestand, dan blijft jouw keuze staan. **Duits en Frans** bereiken nu ook het verbindingsscherm, de wizard en de statusregel eronder. **Twee Yaesu's van hetzelfde type kunnen verschillende instellingen houden**: SSB-omschakelen bij PTT, toestemming om geheugens te schrijven en welke kant van de USB-audio je neemt waren gedeeld, dus toestemming geven op de ene radio gaf hem ook op de andere. ThetisLink vraagt nu aan de **poort** welke radio eraan hangt in plaats van het uit het slotnummer af te leiden: een FTX-1 in slot 1 kreeg het menu van een 991A. **Rijen die niet van toepassing zijn worden niet getoond** (rogerbeep, DX-spots zonder cluster, diversity op een enkele ontvanger), en een radioslot heet "Yaesu 1" tot de server zegt wat het is. De **chat** legt uit wat een relay doet en is altijd bereikbaar; een antwoord van de beheerder dat je wegklikt blijft weg (per machine onthouden, dus wegklikken op de telefoon laat het in het servervenster staan), en de strook met die antwoorden is begrensd en scrollt, zodat hij niet meer het hele venster neemt. En **een instellingenbestand dat niet gelezen kan worden wordt niet meer overschreven**. Aan de wire komt er een vlagbit bij (server zonder DX-cluster), geinverteerd zodat een oudere kant zich precies als voorheen gedraagt; stock Thetis v2.10.3.x volstaat. |
| **2.9.1** | **Een gat is de codec weer, en audio uitzetten is stil.** 2.9.0 voegde een ruisgenerator toe die er nooit had gezeten; die maakte een wegval harder en scherper dan de band waarvoor hij inviel. Eruit. Wat een gat vult is de eigen verhulling van de codec en niets erbovenop, zoals sinds het begin. **Audio uitzetten is meteen stil**, dat was nooit de generator maar de poort: audio uitzetten stopt de stroom aan de serverkant, de client las dat als een wegval en bleef de stilte vullen. **Een stroom die je uitzet vergeet wat hij hoorde**, op alle zes de kanalen en ook bij een herverbinding. **Een station dat alleen naar een radio luistert houdt zijn verbinding** net zo goed als elk ander: audio uit een radio telde niet mee als levensteken, waardoor die controle aan de hartslag alleen hing. **60m is weer een band**: de knop bleef grijs, 60m kon geen bandgeheugen houden, en de knop landde 500 Hz onder de band; nu op 5.354 MHz. De server schrijft bij het opstarten de schermindeling in zijn log. Wire-protocol ongewijzigd t.o.v. 2.9.0; stock Thetis v2.10.3.x volstaat. |
| **2.9.0** | **Een onderbreking klinkt weer als de band, een telefoon overleeft een netwerkwissel, en chat + probleem melden.** Verhulling liep altijd door de smalbandige decoder, dus met breedbandige audio kwam er stilte in plaats van ruis, en alleen kanaal 0 probeerde het uberhaupt. Elke stroom decodeert, corrigeert en verhult nu in zijn eigen formaat; beide radio's, beide VRX en RX2 verhullen nu ook. **Netwerkwissel**: wisselen tussen WiFi en mobiel liet de bediening werken en het geluid weg, tot de app werd afgeschoten; twee fouten, een aan elke kant. **Chat en probleem melden** voor stations op een relay: een ruimte gedeeld met de andere gebruikers, en een meldknop die rechtstreeks naar de beheerder gaat met de log erbij, opgeschoond en zichtbaar voordat hij weggaat. Beide optioneel. **Android houdt een eigen logbestand bij**: de systeemlog rolt binnen minuten weg. De app is niet langer debugbaar, dus `adb run-as` werkt niet meer. De server zegt **waarom een radio ontbreekt** als Windows de COM-poort aan een ander programma gaf. Backwards-compatible met 2.8.x; stock Thetis v2.10.3.x volstaat. |
| **2.8.0** | **De gegevens van de radio staan er zodra je verbindt, PTT wordt losgelaten als de radio dat al heeft, en de FTX-1-tonen werken in de praktijk.** Geheugenkanalen, tonen en EX-instellingen worden **eenmalig bij het verbinden van de radio** gelezen en door de server bewaard; elke client wordt daarna uit die kopie bediend in plaats van de radio opnieuw zijn kanalen te laten langslopen. **Time-out timer:** heeft de radio er een ingesteld, dan laat ThetisLink de PTT net vóór die grens zelf los in plaats van door te zenden terwijl de set al gestopt is; de FTX-1 meldt bovendien zijn werkelijke zendtoestand, zodat ook een storing of de PTT op de set zelf de uitzending hier beëindigt. **FTX-1-tonen:** die radio kan een toon niet opslaan in een geheugenkanaal via CAT, dus ThetisLink bewaart ze in zijn eigen lijst en zet de juiste toon telkens als de radio op een kanaal landt: schrijven naar het geheugen van die radio staat standaard uit en vraagt eerst om een akkoord. De **geheugentabel toont waar de radio staat**: groen voor het kanaal waar hij op staat, oranje voor het kanaal dat je verliet toen je naar VFO ging, en één klik ergens in de rij brengt je terug; dubbelklikken opent de bewerkvelden. De **vensterschikker is één implementatie** geworden, gedeeld door de desktopclient en de server-GUI, die daarmee de UI-schaal, het 18×18-raster en vijf schikgeheugens krijgt. Opgelost: de **V/M-knop overschreef een geheugenkanaal** (in elke uitgave sinds 2.0.0, zonder bevestiging en zonder logregel), de FTX-1 verliet de geheugenmodus niet bij een frequentiewijziging, de EX-menu-keuzelijst liet keuzes vallen (waardoor de TX-time-out niet instelbaar was), en drie **Android**-fouten die in de uitgebrachte 2.7.0-APK zaten: een Yaesu bleef stil zodra je hem aanzette, de geheugenlijst verdween achter het EX-menu, en de EX-instellingen van de FTX-1 toonden kale nummers. Wire-protocol blijft **VERSION 3** en er zijn **geen nieuwe control-ids**; backwards-compatible met 2.7.x. Stock Thetis v2.10.3.15 volstaat. |
| **2.7.0** | **VRX-audio betrouwbaar, CTCSS/DCS vanuit de client, herbouwde niveaumeters en een gedeelde volbandspectrumrij.** VRX-audio start nu betrouwbaar en blijft schoon na afstemmen (drie losse oorzaken zaten onder één symptoom) en een VRX blijft binnen de DDC-band met een spectrum dat de bandrand eerlijk tekent. **CTCSS en DCS per geheugenkanaal** te lezen en te schrijven op de FT-991A (alle 104 DCS-codes; *Tonen uitlezen* loopt de kanalen langs, pauzeert een lopende scan en keert terug naar waar de radio stond). De **niveaubalken meten de verbinding** in plaats van de volumeschuif, vallen binnen een halve seconde terug naar nul als een stroom stopt, en het **Yaesu-ontvangstpad is per model geijkt**. De **volbandspectrumrij wordt gedeeld** door het RX-venster en de VRX op dezelfde DDC, met een vinkje om hem uit te zetten. Wire-protocol blijft **VERSION 3** (drie additieve control-ids); backwards-compatible met 2.6.x. |
| **2.6.0** | **Vensters-schikken omgebouwd tot matrixplaatser, ook in de server-GUI, en een meertalige server.** Rasterkiezer tot 12×12, cellen schilderen met spanning, rechthoek-sleepselectie in één beweging, hoofdvenster meeschikbaar, per monitor. De **server-GUI kreeg dezelfde schikker** plus vertalingen (EN/NL/DE/FR). De **analoge S-meter is herzien** (vaste verhouding, strak om de schaal) en de audioniveaubalken kregen een **peak-hold-streepje**. Opgelost: het aanzetten van een 991A duurde niet meer tientallen seconden, geheugens lezen betrouwbaar in en laden automatisch, uitklappijltjes onthouden hun stand. Wire-protocol blijft **VERSION 3**; backwards-compatible met 2.5.x. |
| **2.5.0** | **Onafhankelijke vensters per kanaal (eigen audio + spectrum), aparte VRX-vensters + een Vensters-schikken-sleepraster (per monitor), S-meter wisselen door erop te klikken, Yaesu op het hoofdscherm met aan/stand-by + TX-vermogen per band, een één-ontvanger-instelling, en een hoog-SWR-alarm.** Backward-compatible met v2.4.x (wire-protocol VERSION blijft 3; de toevoegingen zijn backward-compatible) oude clients negeren de nieuwe trailing-`YaesuStatePacket`-velden (`tx_power_max` + `hi_swr`), en de nieuwe controls zijn per-client gegate (`Rx1Enable` `0x91`, `YaesuStateEnable`/`Yaesu2StateEnable` `0x92/0x93`, `YaesuPowerOnOff`/`Yaesu2PowerOnOff` `0x94/0x95`), plus een `SINGLE_RECEIVER`-heartbeatvlag. Stock Thetis v2.10.3.15 volstaat; geen fork-wijziging. **Elk kanaal** (RX1/RX2/VRX1/VRX2/Yaesu 1–2) is een eigen abonnement: een venster openen zet zijn audio + spectrum aan, sluiten zet ze uit. **VRX1/VRX2 krijgen nu een eigen venster** (waren één gezamenlijk pop-out) en een **Vensters-schikken**-weergave snapt alle open vensters in een layout, toewijsbaar **per monitor**. **S-metertype wissel je door op de meter te klikken** en wordt per kanaal onthouden. **Yaesu op het hoofdscherm** (inschakelen + vensterknop, aanwezigheids-gegate), **"Yaesu N: type"-naamgeving vanaf de server**, **audio/bediening gesplitst** (audio dempen terwijl bedieningsvenster + S-meter/CAT live blijven), **991A aan/stand-by** (`PS`; de FTX-1 is alleen-label omdat zijn USB wegvalt als hij uit staat), en een **TX-vermogensslider per band** (leest bij verbinden de HF/50/144/430-maxvermogensmenu's uit). **Hoog-SWR-waarschuwingstoon** voor de Yaesu-radio's (991A `RI0`, FTX-1 `RI`). Een **één-ontvanger-serverinstelling** verbergt RX2/VRX2 voor een radio met één ontvanger. **Android**: de 991A aan/stand-by-knop, plus een Yaesu-eerst Radio-tabblad als er geen Thetis is geconfigureerd (de schakelaar wordt audio aan/uit). **Meertalig** (EN-basis + NL/DE/FR; desktop-taalpicker in het Server-tabblad, Android volgt de telefoon-taal met EN-fallback). **Yaesu-bediening grijst nu per band/mode uit** (991A OM-geverifieerd: IPO/ATT/ATU alleen HF-50 MHz, BK-IN/APF alleen CW, Contour grijs in CW) en de 991A-modes **CW/CW-R heten nu CW-L/CW-U**. **Memory→VFO**: de frequentie verzetten op een geheugenkanaal kopieert het naar VFO-A (mode behouden) en volgt je nieuwe frequentie (991A + FTX-1). De client **volgt nu ook de fysieke CLAR-knop** op de 991A (uit het IF-statusbericht, óók in memory-mode). |
| **2.4.4** | **WebSDR per radio + Yaesu Mem+/Mem- slaat lege kanalen over + delete-rij-popup.** Geen wire-protocol-wijziging (`VERSION` blijft 3, volledig interoperabel met v2.4.x); stock Thetis v2.10.3.15 volstaat; geen fork-wijziging; Android functioneel ongewijzigd (APK herbouwd). De **WebSDR-selectie wordt nu per radio onthouden** (Thetis / FT-991A / FTX-1 onafhankelijk; favorieten blijven een gedeelde pool). **Yaesu Mem+ / Mem- slaat nu lege geheugenkanalen over**: springt naar het volgende/vorige gevulde kanaal i.p.v. vast te lopen op een gat (991A en FTX-1). **Een geheugen-rij verwijderen toont een korte popup** (alleen lokaal uit de lijst; een kanaal wissen kan alleen via de front-knop van de radio, niet via CAT) i.p.v. een vaste regel boven de tabel. De **spatiebalk keyt nu de Yaesu-radio als zijn pop-out-venster de focus heeft**, en de main-window-PTT-knop wordt niet meer rood als er geen Thetis geconfigureerd is. |
| **2.4.3** | **Duidelijkere relay-verbinding + kleur-gecodeerde clientlijst + slider-muiswiel.** Geen wire-protocol-wijziging (`VERSION` blijft 3, volledig interoperabel met v2.4.x); stock Thetis v2.10.3.15 volstaat; geen fork-wijziging; desktop + Android beide bijgewerkt (APK herbouwd). Bij een relay-verbinding toont het verbindingsgedeelte **"Via relay: &lt;station&gt;"** + relay-status i.p.v. het (irrelevante) directe server-IP. De clientlijst op de server **kleurt** elke client naar verbindingstype (direct = blauw, relay = cyaan). **Muiswiel-scroll op elke desktop-slider.** Een **herstart-melding** verschijnt nu bij het aan- én uitzetten van de relay (desktop + Android). Docs verduidelijken dat de server **beide** methodes tegelijk bedient: elke client kiest zelf. |
| **2.4.2** | **Bugfix-patch (opgenomen audio afspelen via de radio).** Eén additieve wire-protocol-control (`ThetisTxeq = 0x90`); `VERSION` blijft 3, dus een directe verbinding blijft interoperabel met v2.4.0/v2.4.1. Stock Thetis v2.10.3.15 volstaat; geen fork-wijziging; Android functioneel ongewijzigd (APK herbouwd). **Opgenomen audio uitgezonden via de radio is niet meer overgemoduleerd**: playback omzeilt nu de live-mic-keten (EQ/compressor/AGC + 4×-boost) en gaat schoon op lijnniveau naar buiten voor Thetis en beide Yaesu-radio's; **playback naar de 2e Yaesu (FTX-1)** komt nu door; **Thetis TX-EQ wordt tijdens playback automatisch omzeild en daarna exact op de vorige stand hersteld**; een **play-volume-schuif** (0–2×) en een **zend-niveaumeter tijdens playback** toegevoegd; **RX-audio blijft hoorbaar tijdens TX** (de interne-speaker-mute hangt nu aan PTT-spike-protectie). |
| **2.4.1** | **Bugfix-patch.** Volledig interoperabel met v2.4.0 (wire-protocol VERSION 3 ongewijzigd; stock Thetis v2.10.3.15 volstaat). De **rotor (MCP2221A)** is nu vanuit een schone conf te koppelen (het koppel-scherm ontbrak: alleen tuners hadden er een); de **Settings-knop** verdwijnt niet meer na een MCP2221A-scan; **opgenomen audio afgespeeld via de radio** (TX-inject) speelt niet meer te langzaam/hakkelend (het TX-pad negeerde de opname-rate; speaker-playback was al goed); **FT-991A-geheugen 100–117** (PMS-kanalen) wordt nu ook ingelezen (stopte bij 099). FTX-1 ongewijzigd. |
| **2.4.0** | **Brede release: relay v2 (lage-latency UDP-audio + automatische TCP-terugval + beheer-dashboard), Yaesu SSB-via-USB + TX-compressor/AGC + clarifier, grote Android Yaesu-pariteit, uitgebreide verbindingsmonitoring en desktop-thema's.** Backwards-compatible met v2.3.x; wire-protocol VERSION 3 ongewijzigd; alle relay-toevoegingen zitten in de aparte relay-laag en de relay-tunnel, niet in het radio-protocol. **Relay** (self-hosted VPS, bron + Docker): station en client verbinden uitgaand (wss/TCP 443 voor besturing+spectrum, UDP 443 voor audio+PTT), werkt achter CGNAT/zonder port-forward. **Automatische UDP→wss-terugval** (make-before-break) met een **transport-indicator** op desktop én Android; UDP-tokens roteren periodiek. **Beheer-dashboard** met Argon2id-login, apparaat-/stationbeheer met verbruik/quota per device en een **database-backup**-knop. **Yaesu**: **SSB-zenden via USB-audio** (991A schakelt per PTT SSB MIC SELECT=REAR + PORT SELECT=USB; FTX-1 laat zijn interne auto-modulatiebron ongemoeid; auto-DATA alleen FM→DATA-FM, niet SSB; hybride per-PTT-routing + Exit), client-side **TX-compressor + AGC** per radio, **clarifier (RIT/XIT)**. **Android Yaesu-pariteit**: dual-radio-selector, volledig DSP-paneel, touch freq-tuning, interne ATU. **Databesparing mobiel** (geen Thetis-RX naar Yaesu-only clients; Yaesu-data alleen bij open venster). **Verbindingsmonitoring** fors uitgebreid (per-stream jitter/buffer/packets/loss + bandbreedte-uitsplitsing, desktop+Android). **Desktop-thema's** (Classic/Dark/Slate/Custom). Robuustheid: hoofdvenster-zelfherstel, jitter-buffer-resync bij stream-herstart, spectrum-bin-begrenzing als vangnet. **WebSDR herlaad-knop.** Geen Thetis-fork-wijziging: stock v2.10.3.15 volstaat. |
| **2.3.0** | **Synchrone AM (SAM-PLL) + AM auto-tune + instelbare TX-modulatiebandbreedte.** Backwards-compatible met v2.1.x/v2.2.0: wire-protocol VERSION 3 ongewijzigd; nieuwe packet-/control-types (0x2A/0x2B, control 0x75–0x79) zijn additief en per-client gegate. **SAM** is nu een echte synchrone AM-demodulator (kritisch gedempte carrier-tracking PLL, WDSP `amd.c`-stijl, ±3 kHz vangbereik) i.p.v. pseudo-SAM; **auto-tune-to-carrier** laat de luisterfrequentie/VFO de draaggolf volgen via een twee-traps ruis-robuuste AFC. **Per-VRX audiobandbreedte** NB/WB/Auto, onafhankelijk per kanaal. **Instelbare TX-modulatiebandbreedte** in het desktop Thetis-tabblad (Volg RX of onafhankelijk low/high, 0–8 kHz), met symmetrische filter-mirror in AM/SAM/DSB/FM. Fixes: mode-wissel tijdens PTT niet meer doorgegeven (Thetis-desync-workaround), Follow-RX direct beschikbaar bij verbinden, automatisch terughalen van pop-out-vensters van een losgekoppelde monitor + handmatige "Recenter windows"-knop. Android ongewijzigd (geen VRX). Geen Thetis-fork-wijziging: stock v2.10.3.14+ volstaat. |
| **2.2.0** | **Virtuele ontvangers (VRX) + tweede Yaesu-radio (FT-991A + FTX-1).** Backward-compatible met v2.1.x: wire-protocol VERSION 3 ongewijzigd; de nieuwe packet-types (0x21–0x29) zijn additief en per-client gegate, dus v2.1.x-clients ontvangen ze nooit. **VRX1/VRX2** virtuele ontvangers uit de brede DDC-stroom via een FFT-channelizer, elk met eigen frequentie, mode (USB/LSB/AM/SAM/FM), filter, high-res spectrum/waterval en S-meter in één gezamenlijk popout-venster; NB/WB Opus-audio; per-bucket frequentiegeheugen + persistentie. **Dual-radio** tweede Yaesu-kanaal met model-autodetect (`ID;` 0670/0840), per-radio audio/CAT/geheugen, `RadioInfo`-paneelnaamgeving, **FTX-1 WIRES-X** EX-menu en een **software-squelch** (alleen FM-familie). **Schakelbare RX-bandbreedte** (Thetis + VRX + Yaesu, alleen ontvangst) en een **`#N` audio-device-index** voor identieke USB-codecs; dynamische WAV-opnamerate. Geïllustreerde VRX-leerboeken online (zie Documentatie). Pair met **Thetis fork PA3GHM TL2-4**; stock Thetis blijft ondersteund. |
| **2.1.0** | **Yaesu G-1000DXC rotor via MCP2221A, opt-in wideband Thetis RX, Amplitec reconnect, RX2 filter-fixes.** Backwards-compatible met v2.0.4: wire-protocol ongewijzigd; 2.0.4-clients praten gewoon met 2.1.0-server (en omgekeerd). **Yaesu G-1000DXC rotor-backend** als 3e optie naast EA7HG en PstRotator: directe aansturing via Adafruit MCP2221A breakout (5 V mod), met soft-start/soft-stop ramp (1-200 %/s, default 50%), adaptive ADC poll-rate (30 Hz tijdens beweging / 1 Hz bij stilstand, mediaan-filter tegen 50/100 Hz netvoeding-ripple), kortste-route optie voor rotors met overlap-zone (max_deg > 360°), en kalibratie-wizard (Park CCW / Park CW). **Opt-in wideband Thetis RX** via fork-extensie: breekt geen stock-Thetis pad. **Amplitec 6/2 reconnect** na power-cycle + venster verschijnt ook bij offline-start (was: venster bleef onzichtbaar tot server-restart). **RX2 mode-switch filter-restore** (modulation-handler honoreert server filter-update bij modus-wissel) + per-channel filter-edge drag (RX1/RX2 drag-state gescheiden). **Yaesu EQ profile mic-gain persistence** (mic-slider wordt mee opgeslagen met band/treble); **scherpere TX resampler anti-alias filter**. **Modulaire multi-tuner wizard** met per-slot Add/Rename/Delete, classificatie-scan, inklapbaar MCP2221A-blok. **Status-paneel scroll-stabiliteit** (snapshot-cache bij lock-contentie; MCP2221A uitgeklapte sectie springt niet meer terug omhoog). UI-polish: chevron-labels op alle collapsible toggles, Settings-tab ScrollArea, Amplitec antenne-rename via right-click. Pair met **Thetis fork PA3GHM TL2-4** voor de volledige feature-set; stock Thetis blijft ondersteund. |
| **2.0.4** | **Bandbreedte-toolkit, preventieve TX-inhibit, power-cap, PstRotator.** Backwards-compatible met v2.0.3: wire-protocol uitsluitend additief. **Preventieve RX-only TX-inhibit** via nieuw `rx_only_ex` TCI-commando (vereist Thetis-fork PA3GHM TL2-3): MOX/spatiebalk/hardware-PTT/VOX worden aan de bron geweigerd op een RX-only Amplitec-positie, niet reactief teruggeflipt; stock Thetis valt terug op de reactieve `ZZTX0` catch-all. **Reactieve RF-power cap per positie** met PA-eigen DriveDown (SPE + RF2K-S), mode-multipliers (SSB/CW × 1.0, AM × 0.5, FM/DIG × 0.4); rate-limit 1 s/stap: korte CW-bursts (<1 s) kunnen de reactieve cap passeren, preventieve dekking bestaat alleen op RX-only posities. **PstRotator UDP/XML rotor-backend** (host = numeriek IP-adres, geen DNS). **Server-tab bandbreedte-monitor** (Down/Up Kbit/s, klikbaar voor per-stream breakdown): telt UDP application-payload bytes (de Windows-netwerkmeter leest ~1,5-2× hoger door IP/UDP/Ethernet-headers). **Per-client DX-spots opt-out** (Desktop + Android Settings), met server-side dedup (~90 Kbit/s broadcast storm → ~6 Kbit/s). **WebSDR favorites edit-toggle**. Server-log cleanup (PowerCap state-change-only + DXC reconnect 1-regel-per-cycle). |
| **2.0.3** | **Multi-tuner release + wire-protocol breaking change.** Twee fysieke StockCorner JC-4s/JC-3s tuners parallel via Adafruit MCP2221A USB-HID breakouts (vervangt de v2.0.2 serial-port RTS/CTS aansturing); per-tuner threshold + hysterese schuiven op de gele tune-status draad (1 MΩ + 1 MΩ deler, default 2.25 V / 0.50 V); board scan + serial programming UI; automatische USB-reconnect; inklapbaar MCP2221A-blok in het status-paneel. Daarnaast: S-meter herschreven met drie bronnen (Sig peak-hold, Avg true-mean, MaxBin), `rx_channel_sensors_ex` subscription, S9-frequency band shift; CTUN coupled-recenter + RX1/RX2 spectrum-mirror; MIDI client-side VFO-coalesce + auto-recenter handshake met de Thetis-fork; per-PA drive-snapshot persistence over proces-restart heen; collapsible window-states onthouden. **Wire-protocol u8 bumped van 2 → 3** (S-meter payload herschikt); v2.0.2-clients tegen v2.0.3-server (en omgekeerd) krijgen `ProtocolVersionMismatch` met gelocaliseerde melding ("Server is te oud" / "Client is te oud"). |
| **2.0.2** | **Log-spam hotfix:** server-side `DiversityPhaseEx`, `DiversityGainEx` en `DiversityGainMultiEx` notifications loggen nu alleen INFO bij echte value-change. Thetis pusht deze elke diversity-tick (~10-20 Hz), waardoor het server-log per sessie honderdduizenden regels telde. Functioneel gedrag en wire-protocol ongewijzigd: volledig interoperabel met v2.0.0 / v2.0.1. |
| 2.0.1 | **Connect-ervaring release:** first-run 4-stappen setup-wizard (Vind server → Wachtwoord → 2FA → Verbonden), mDNS local-network discovery (auto-vind servers op hetzelfde WiFi/LAN), 9 gedifferentieerde connect-states met platform-bewuste NL/EN hints, server Status-paneel (bind-adres, TCI-status, actieve clients met RTT/loss/jitter, audio-routing chips, recente connect-pogingen), slimme TciUnreachable hint (weet of Thetis draait, opstart of gestopt is), server-side RX2 audio-filter fix (geen fantoom CH2-stream meer als RX2 uit staat), Setup-wizard opnieuw starten knop. Wire-protocol ongewijzigd (VERSION = 2): volledig interoperabel met 2.0.0. |
| 2.0.0 | **TL2 release:** Yaesu auto-DFM PTT-toggle (FM ↔ DATA-FM met memory-restore), server-side CTUN auto-recenter, live diversity null-circle broadcast (Smart/Ultra), filter-preset push (F1..VAR2/NONE), per-RX DDC sample rate (48..1536 kHz), `tci_caps_ex` capability broadcast, DX cluster click-to-tune, SWR display in TX meter, CW keyer + macros over TCI, single-TCI-only architectuur (geen aparte CAT meer), wire-protocol VERSION = 2 |
| 1.0.0 | Eerste publieke release op `cjenschede/ThetisLink` |
| 0.5.0 | Yaesu FT-991A ondersteuning, Bluetooth headset (Android), diversity ontvangst fix, TCI besturingselementen, RF2K-S reset, PTT modi, DX Cluster |
| 0.4.9 | Wideband Opus TX, device switch fix |
| 0.4.2 | Configureerbaar FFT formaat, dynamische spectrum bins, Android power knop fix |
| 0.4.1 | WebSDR/KiwiSDR integratie, frequentie sync, TX spectrum auto-override |
| 0.4.0 | TCI WebSocket, waterval click-to-tune Android |
| 0.3.2 | MIDI controller ondersteuning, PTT toggle met LED, Mic AGC |
| 0.3.1 | Band geheugen, FM filter fix, macOS client |
| 0.3.0 | Volledige RX2/VFO-B ondersteuning, DDC spectrum+waterval |





