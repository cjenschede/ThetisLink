# ThetisLink v2.15.0: Installatiehandleiding

ThetisLink is een remote bediening voor je SDR: audio, spectrum, PTT en volledige radiobediening over het netwerk via TCI WebSocket. **ThetisLink werkt met elke radio die Thetis of hpsdr-rs ondersteunt, en met de Yaesu FT-991A en FTX-1**: de radio die dat programma bedient is de radio die je bedient. Zie de compatibiliteit hieronder.

**Compatibiliteit:** ThetisLink praat via TCI WebSocket met het SDR-programma (**Thetis**, of **hpsdr-rs**, stabiel vanaf 0.19.0, zie 2.9) en niet rechtstreeks met de SDR-hardware. Met Thetis werkt het daarom met elk SDR-apparaat dat door **Thetis v2.10.3.15** (officiële release door ramdor) ondersteund wordt: zowel HPSDR Protocol 1 (Hermes, Angelia, Orion) als HPSDR Protocol 2 (ANAN-7000DLE, ANAN-8000DLE, ANAN-G2, Hermes-Lite 2, etc.). Optioneel: Yaesu FT-991A / FTX-1 als tweede radio (via COM-poort).

**PA3GHM Thetis fork (optioneel, aanbevolen voor TL2-extensies):** ThetisLink v2.15.0 werkt prima met stock Thetis v2.10.3.15 via TCI alleen: er is geen aparte CAT TCP verbinding nodig. De PA3GHM fork is een **optionele** vervanger die ThetisLink-specifieke TL2 `_ex` extensies toevoegt bovenop stock Thetis: uitgebreide IQ-bandbreedte tot 1536 kHz (vs de 384 kHz stock cap), `tci_caps_ex` capability-broadcast, server-side CTUN auto-recenter (`auto_recenter_ex`), filter-preset en per-RX DDC-rate push-notificaties, plus diversity auto-null met live cirkel-broadcast. Alle uitbreidingen zitten achter de **"ThetisLink extensions"** checkbox in Thetis en zijn standaard uit; met de vink uit blijft het TCI-gedrag van stock v2.10.3.15 behouden, op een paar fixes van fouten in standaard Thetis na, die altijd gelden (zie de release-notes van de fork). Let op: de fork bevat wel een eigen build-tag, release-notes en About-metadata. Zie de Gebruikershandleiding (`User-Manual.md`) voor details.

**Disclaimer:** Deze software bestuurt radiozenders. Gebruik op eigen risico. De auteur is niet verantwoordelijk voor schade aan apparatuur, storing of overtredingen van regelgeving als gevolg van het gebruik van deze software. Controleer alle veiligheidsfuncties (PTT timeout, vermogensgrenzen) voor het zenden.

---

## Wat zit er in dit pakket?

De twee Linux-pakketten zijn aparte downloads naast de ZIP (zie 2.9).

| Bestand | Beschrijving |
|---------|-------------|
| ThetisLink-Server.exe | ThetisLink Server: draait op de PC naast Thetis |
| ThetisLink-Client.exe | ThetisLink Desktop Client: Windows |
| ThetisLink-2.15.0.apk | ThetisLink Android Client: telefoon/tablet |
| Installatie.md, Installatie.pdf | Deze handleiding (Nederlands) |
| User-Manual.md, User-Manual.pdf | Gebruikershandleiding (Nederlands) |
| Technische-Referentie.md, Technische-Referentie.pdf | Technische referentie (Nederlands) |
| Installation.md, Installation.pdf | Installation guide (English) |
| User-Manual-EN.md, User-Manual-EN.pdf | User manual (English) |
| Technical-Reference.md, Technical-Reference.pdf | Technical reference (English) |
| CHANGELOG.md | Wat er per versie is veranderd |
| LICENSE | Licentie |
| Apache-2.0.txt, OFL-1.1-Source-Code-Pro.txt | Licenties van de twee lettertypen in de PDF's en van de bibliotheken in de APK |
| libopus-BSD-3-Clause.txt | Licentie van de Opus-codec (libopus) die in alle drie de programma's zit |
| UFL-1.0.txt, Hack-Regular.txt, emoji-icon-font-MIT.txt | Licenties van de lettertypen in de server en de desktopclient |
| WebView2-SDK.txt | Licentie van de WebView2-loader in de Windows-desktopclient |
| sbom.spdx.json, THIRD-PARTY-LICENSES.html | De onderdelen van de programma's (SBOM) en de licentieteksten van de Rust-bibliotheken |
| NOTICE.md, ATTRIBUTION.md | Licentie- en bronvermeldingen |
| thetislink-relay-source.tar.gz | Broncode van de relay-server |
| SHA256SUMS.txt | Checksums ter verificatie |

> **Configuratiebestanden:** `thetislink-server.conf` en `thetislink-client.conf` zijn **niet bijgesloten**. Ze worden aangemaakt zodra je in de server op **Save & Start** klikt, en in de client zodra je instellingen opslaat (in dezelfde map als de exe). Tot dat moment is er geen bestand, en dat is precies wat de kale eerste start mogelijk maakt. Dit is consistent met v2.0.2: bestaande gebruikers houden hun eigen instellingen.

---

## Overzicht

Thetis praat met de ThetisLink Server via één TCI WebSocket-verbinding; de client(s) verbinden vervolgens met die server. Voor die verbinding tussen client en server zijn er **twee methodes**: kies degene die bij jouw netwerk past. Via de relay zoekt de verbinding daarna zelf een kortere weg (methode 2b), en op een netwerk zonder UDP neemt ze een noodroute.

### Methode 1: directe verbinding

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server <-->|"QUIC (UDP) :4580"| Desktop[ThetisLink Desktop Client<br>Windows]
    Server <-->|"QUIC (UDP) :4580"| Android[ThetisLink Android Client<br>telefoon]
```

De client bereikt de server **rechtstreeks** over UDP-poort 4580, met een versleutelde QUIC-verbinding. Op je eigen netwerk (LAN/WiFi) werkt dit meteen. Van buiten je netwerk kan het ook direct, mits je **port forwarding** instelt (de router stuurt UDP 4580 door naar de Server-PC) en een eigen publiek IP-adres hebt.

### Methode 2: via een relay (v2.4.0)

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server -->|"uitgaand TCP + UDP :443"| Relay[Relay op externe server<br>VPS]
    Desktop[ThetisLink Desktop Client] -->|"uitgaand TCP + UDP :443"| Relay
    Android[ThetisLink Android Client] -->|"uitgaand TCP + UDP :443"| Relay
```

Is een directe verbinding **geen optie** (bijvoorbeeld achter **CGNAT** (je krijgt geen eigen publiek IP-adres) of zonder toegang tot de router) dan verbinden de server én de client allebei *uitgaand* met een **relay op een externe server (VPS)**; er is dan geen port forward nodig. Deze methode heeft dus wél een **afhankelijkheid van die externe relay-server**. De relay kun je zelf hosten, of PA3GHM voegt je op verzoek tijdelijk toe (beperkt aantal plekken); PA3GHM mag een verzoek weigeren of ermee stoppen.

### Methode 2b: via de relay gevonden, daarna rechtstreeks (v2.13.0)

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server -.->|"aanmelden :443"| Relay[Relay op externe server<br>VPS]
    Client[ThetisLink Client] -.->|"aanmelden :443"| Relay
    Client <==>|"QUIC rechtstreeks<br>D+R: over internet<br>L+R: eigen netwerk :4580"| Server
```

Met de relay ingesteld verbindt de client eerst via de relay (**R**). Nadat het wachtwoord is gecontroleerd,
probeert hij met hulp van de relay een rechtstreekse weg naar de server: door beide routers heen (**D+R**), of over je
eigen netwerk als client en server achter dezelfde router zitten (**L+R**). Lukt dat, dan loopt dezelfde verbinding
rechtstreeks verder, zonder onderbreking; de relay blijft regelaar en vangnet. Je hoeft daarvoor geen poort door te
zetten. Lukt het niet (niet elk netwerk laat het toe) dan blijft de verbinding gewoon via de relay lopen. Staat op de
server **Rechtstreeks verbinden toestaan** uit, dan wordt het niet geprobeerd.

### Noodroute: via de relay over TCP (v2.13.0)

```mermaid
flowchart LR
    Thetis[Thetis SDR] <-->|"TCI WebSocket :40001"| Server[ThetisLink Server]
    Server -->|"uitgaand :443"| Relay[Relay op externe server<br>VPS]
    Client[ThetisLink Client<br>netwerk zonder UDP] -->|"alleen TCP :443 (wss)"| Relay
```

Laat het netwerk van de client geen UDP door (sommige hotels, bedrijven en gastnetwerken), dan gaat dezelfde
versleutelde verbinding over de TCP-lijn naar de relay (**R (TCP)**). Dat gaat vanzelf; er is niets in te stellen. Het
kost wat vertraging, en af en toe kun je een hik horen.

> **De server ondersteunt beide methodes tegelijk.** Een client die het adres van de server intypt verbindt rechtstreeks, een client met de relay ingesteld via de relay. Via de relay zoekt de verbinding daarna zelf een rechtstreekse weg. Wil je dat niemand rechtstreeks binnenkomt, zet dan op de server **Rechtstreeks verbinden toestaan** uit (alleen met een ingestelde relay).

> Beide methodes staan volledig uitgewerkt in [Netwerk](#netwerk) verderop (secties *Gebruik via internet* en *... met de relay*).

**Wat er over de verbinding gaat** (bij beide methodes gelijk):

**Thetis -> ThetisLink Server** (één TCI WebSocket-verbinding):
- Audio (RX en TX streams), spectrum/waterfall (IQ data), besturing (frequentie, mode, controls)

**ThetisLink Server -> ThetisLink Clients**:
- Alles (audio, spectrum, besturing, apparaatstatus) in één verbinding per ThetisLink Client (één versleutelde QUIC-verbinding: rechtstreeks via UDP 4580, of door de relay)

---

## Vereisten

| Component | Vereiste |
|-----------|---------|
| **ThetisLink Server OS** | Windows 10 of 11 |
| **Thetis** | v2.10.3.15 (ramdor) of PA3GHM fork |
| **SDR hardware** | Elk HPSDR-apparaat dat door Thetis ondersteund wordt (Protocol 1 of 2) |
| **ThetisLink Desktop Client** | Windows 10 of 11 |
| **ThetisLink Android Client** | Android 8.0 (Oreo) of hoger, arm64 |
| **Netwerk** | WiFi of LAN, UDP poort 4580 beschikbaar |

Geen administrator-rechten nodig voor de ThetisLink Server of ThetisLink Clients, en geen Microsoft Visual C++ Redistributable: sinds v2.13.1 dragen beide Windows-programma's hun eigen C-runtime mee. ADB is optioneel (alleen nodig voor APK installatie via command line).

---

## Stap 1: Thetis voorbereiden

### 1.0 PA3GHM Thetis fork installeren (aanbevolen)

De PA3GHM fork is een aangepaste versie van Thetis met ThetisLink-specifieke uitbreidingen. **ThetisLink v2.15.0 werkt het best met Thetis-fork build PA3GHM TL2-18**, die tegelijk met ThetisLink v2.13.0 uitkwam. Eerdere fork-builds werken ook, met minder fork-only features; stock Thetis v2.10.3.15 blijft de fallback. Installatie:

1. Installeer eerst de officiele **Thetis v2.10.3.15** via de standaard installer (als je dat nog niet hebt)
2. Download `Thetis.exe` en `ChannelMaster.dll` van de PA3GHM fork: **release `TL2-18`** op [cjenschede/Thetis](https://github.com/cjenschede/Thetis/releases) (branch `thetislink-tl2`)
3. Maak een **backup** van de originele `Thetis.exe` en `ChannelMaster.dll` in de Thetis installatiemap (bijv. hernoem naar `Thetis-original.exe` en `ChannelMaster-original.dll`)
4. Kopieer de PA3GHM `Thetis.exe` en `ChannelMaster.dll` naar de Thetis installatiemap (overschrijf de originele). Kopieer ze **samen**: een oudere `ChannelMaster.dll` naast de nieuwe `Thetis.exe` start wel, maar mist een deel van de fork
5. Kopieer `ReleaseNotes.txt` naar dezelfde map (overschrijf de bestaande)
6. Start Thetis: in de titelbalk verschijnt "PA3GHM TL2-18" achter het versienummer

> De fork wijzigt `Thetis.exe` en `ChannelMaster.dll`. Alle andere bestanden (database, instellingen) blijven ongewijzigd. Je kunt altijd terug naar de originele versie door beide backups terug te zetten. Gebruik je de knop **TL Lean**, zet hem dan uit vóórdat je Thetis afsluit, als je daarna een andere Thetis op dezelfde instellingen start.

> **hpsdr-rs in plaats van Thetis?** Dan geldt deze stap niet. Zet in de server het TCI-adres op het adres en de poort
> waarop hpsdr-rs zijn TCI-server aanbiedt (dat staat in hpsdr-rs), en ga verder met stap 2. Zie ook 2.9.

### 1.1 TCI Server in Thetis inschakelen

Setup -> Serial/Network/Midi CAT -> Network -> groep **TCI Server**:

1. Zet het **Bind IP:Port** veld op **`0.0.0.0:40001`**
   - `0.0.0.0` = luister op alle netwerk-interfaces (loopback + LAN)
   - `40001` = de poort die de ThetisLink Server standaard verwacht
   - **Let op:** Thetis staat standaard op `127.0.0.1:50001`. Beide waarden moeten dus actief gewijzigd worden.
2. Vink **TCI Server Running** aan

> **Waarom `0.0.0.0` en niet `127.0.0.1`?** Met `0.0.0.0` is de Thetis TCI-server bereikbaar voor:
> - de **ThetisLink Server** op dezelfde PC (die gebruikt `ws://127.0.0.1:40001`)
> - **netwerk-apparaten** die rechtstreeks met Thetis praten (bijv. een **RF2K-S PA** op een ander IP in het LAN)
> - **remote toegang via router/internet** (port-forwarding op poort 40001)
>
> Met alleen `127.0.0.1` werkt enkel het lokale ThetisLink Server-pad: netwerk-apparaten en remote toegang vallen weg.
>
> Wil je niet wijd-open binden, klik dan op **IPv4** (knop naast het Bind-veld); Thetis vult dan je lokale LAN-IP in. Dat beperkt bereikbaarheid tot het LAN.

Bij de PA3GHM Thetis fork, op dezelfde tab:
1. Vink **ThetisLink extensions** aan

> ThetisLink gebruikt uitsluitend TCI voor radio-besturing. De TCP/IP CAT-server in Thetis hoeft niet aan te staan voor ThetisLink, die is alleen nodig als je een apart loggings-programma of derde-partij CAT-client direct aan Thetis wilt koppelen.

---

## Stap 2: ThetisLink Server (TL2) instellen

### 2.1 ThetisLink Server starten

Kopieer `ThetisLink-Server.exe` naar een map op de Thetis-PC. Dubbelklik om te starten: geen installatie of administrator-rechten nodig.

De ThetisLink Server opent een GUI-venster waarin je alles configureert. Zolang er nog geen `thetislink-server.conf` is, start hij **kaal**: alle apparaten (Amplitec, tuners, SPE, RF2K-S, UltraBeam, rotor, DX-cluster), de tweede ontvanger en alle "venster openen bij starten"-vinkjes staan uit. Je hoeft dus niets uit te zetten: je zet alleen aan wat je daadwerkelijk hebt aangesloten. De **taal** volgt bij die eerste start de weergavetaal van Windows als ThetisLink die heeft (NL/DE/FR), en anders Engels.

Er wordt bij het opstarten nog niets weggeschreven: het conf-bestand verschijnt pas als je op **Save & Start** klikt. Eén ding is daarbij verplicht: zonder **wachtwoord** start de server vanuit de GUI niet. (Een server die met opdrachtregelargumenten wordt gestart, heeft er ook een nodig: hij leest het wachtwoord uit de bewaarde instellingen en start niet zonder.) Dat is de enige instelling die je moet invullen om te kunnen verbinden; zie 2.6.

Eén server per pc: start je een tweede ThetisLink Server op dezelfde pc, dan zegt die dat er al een geopend is, en stopt (v2.13.1).

### 2.2 Verbinding met Thetis configureren

Vul in de ThetisLink Server GUI in:

| Instelling | Waarde | Toelichting |
|-----------|--------|-------------|
| **TCI** | `ws://127.0.0.1:40001` | TCI WebSocket adres van Thetis |

Als Thetis op dezelfde PC draait (aanbevolen), zijn de standaardwaarden al correct, mits je in stap 1.1 de Thetis TCI Server op `0.0.0.0:40001` (of `127.0.0.1:40001`) hebt ingesteld.

### 2.3 Externe apparaten (optioneel)

In de ThetisLink Server GUI kun je externe apparaten aansluiten. Elk apparaat heeft een enable/disable vinkje: uitgeschakelde apparaten behouden hun configuratie maar worden niet opgestart.

| Apparaat | Verbinding | Instelling |
|----------|-----------|-----------|
| Amplitec 6/2 antenneswitch | Serieel (USB) | COM poort, 19200 baud |
| JC-4s / JC-3s antennetuner (*) | USB-HID | Adafruit MCP2221A breakout (zie hieronder) |
| SPE Expert 1.3K-FA PA | Serieel (USB) | COM poort, 115200 baud |
| RF2K-S PA | HTTP REST | IP:poort (bijv. `192.168.1.3:8080`) |
| UltraBeam RCU-06 antennecontroller | Serieel (USB) | COM poort |
| EA7HG Visual Rotor | UDP | IP:poort (bijv. `192.168.1.4:3010`) |
| PstRotator (uitgaand) | UDP/XML | host:poort van de PstRotator-PC (bijv. `192.168.1.5:12000`) + lokale feedback-poort `12001`; werkt voor elk rotormodel dat PstRotator zelf ondersteunt |
| Yaesu G-1000DXC rotor (**) | USB-HID | Adafruit MCP2221A breakout in 5 V-mode, BST82 gate-switches op pin 1/2 + DAC op pin 3 + ADC via 1,8 k + 2,2 k deler op pin 4 |
| Yaesu FT-991A / FTX-1 | Serieel (USB) | COM poort (zie hieronder) |

> (*) De StockCorner JC-4s en JC-3s tuners hebben geen standaard seriele interface. Vanaf v2.0.3 wordt elke tuner aangestuurd via een **Adafruit MCP2221A USB-naar-HID breakout** met een transistor-trapje op de grey "start"-draad en een 1 MΩ + 1 MΩ spanningsdeler op de yellow "tune-status"-draad. Tot zes tuners worden parallel ondersteund; elk bord krijgt een uniek USB-serienummer dat je vanuit het server status-paneel kunt programmeren. De volledige wiring + UI-flow staat in de Gebruikershandleiding (`User-Manual.md`). Dit is geen kant-en-klaar product: neem contact op voor details.

> (**) Vanaf v2.1.0 kan de **Yaesu G-1000DXC** ook direct vanuit de ThetisLink-server aangestuurd worden via een **Adafruit MCP2221A breakout in 5 V-mode**, zonder tussenkomst van EA7HG of een ander controller-programma. Op de breakout zitten twee BST82 low-side switches (CW/CCW) plus een 5-bit DAC voor de snelheidsregeling en een ADC voor positie-terugkoppeling via een 1,8 kΩ + 2,2 kΩ spanningsdeler (ratio 1,818): sommige G-1000DXC units halen ~7,3 V op pin 4 bij 450°, dus de eerder gebruikelijke 1,8 kΩ + 10 kΩ-deler clipt bij hoge graden. De rotor-backend ondersteunt soft-start/soft-stop ramp, adaptive ADC-poll (30 Hz tijdens beweging / 1 Hz bij stilstand met mediaanfilter tegen netvoeding-ripple), een kortste-route-optie voor rotors met overlap-zone (`max_deg > 360°`) en een Park CCW / Park CW kalibratie-wizard. De volledige hardware-specs en wiring staan in de Gebruikershandleiding (`User-Manual.md`, sectie "Yaesu G-1000DXC via Adafruit MCP2221A"). Ook dit is geen kant-en-klaar product: neem contact op voor details.

> **De morsepeddel is de uitzondering: die hangt aan de CLIENT.** Vanaf v2.12.0
> lees je een peddel of rechte sleutel van een **Adafruit MCP2221A**-breakout op
> de PC waar de desktopclient draait: niet op de server. Hij staat daarom niet in
> de tabel hierboven en niet in de Server GUI. De pinindeling, de verplichte
> weerstand en de waarschuwing over meerdere MCP2221A-borden in een PC staan in de
> Gebruikershandleiding, sectie "Morsesleutel: peddel op een MCP2221A".

> **Rotor-backend keuze**: in de Server GUI onder *Rotor → backend* kies je tussen **EA7HG Visual Rotor**, **PstRotator (XML/UDP)** of **Yaesu G-1000DXC (MCP2221A)**. Eén tegelijk actief; van het client-paneel uit (kompas, GoTo, Stop) is geen verschil zichtbaar: de keuze bepaalt alleen hoe de server met de rotorhardware praat. Voor PstRotator-setup zie de Gebruikershandleiding, sectie "Rotor backends → PstRotator (XML/UDP)".

#### Yaesu FT-991A / FTX-1 USB driver

De Yaesu FT-991A en FTX-1 gebruiken een **Silicon Labs CP210x** USB-naar-serieel chip. De driver is te downloaden op:

https://www.silabs.com/developer-tools/usb-to-uart-bridge-vcp-drivers

Na installatie van de driver en het aansluiten van de Yaesu via USB verschijnen er **twee COM-poorten** in Apparaatbeheer (bijv. COM5 en COM6). Selecteer de **laagste** van de twee: dit is de CAT/serieel poort. De andere poort is voor USB audio.

Voor Yaesu audio: selecteer in de ThetisLink Server GUI bij het Yaesu apparaat **USB Audio CODEC** als audioapparaat. De ThetisLink Server stuurt dit audiokanaal door naar alle verbonden ThetisLink Clients. Een tweede radio (bijv. FTX-1) meldt zich mogelijk als **USB Audio Device**: kies per radio het juiste apparaat.

> **Belangrijk: schakel Windows audio-verbeteringen uit.** Windows past op opname-apparaten standaard "audio-verbeteringen" (ruisonderdrukking / AGC) toe. Op het USB-audioapparaat van de radio zorgt dit ervoor dat constante bandruis na enkele seconden wegzakt met compressie-artifacten, alsof er een adaptief filter overheen ligt. Schakel dit uit op de server-PC:
>
> 1. Windows-toets → typ `mmsys.cpl` → Enter.
> 2. Tabblad **Opname** → selecteer het USB-audioapparaat van de radio (bijv. *Microfoon (USB Audio CODEC)* voor de FT-991A) → **Eigenschappen**.
> 3. Tabblad **Verbeteringen** → vink **"Alle verbeteringen uitschakelen"** aan → OK. (Windows 11: Instellingen → Systeem → Geluid → klik het opname-apparaat → **Audioverbeteringen → Uit**.)
> 4. Herhaal voor elk aangesloten radio-audioapparaat.
>
> Zonder deze stap blijft de audio helder, maar verdwijnt de ruis onnatuurlijk. Dit wordt door Windows veroorzaakt, niet door ThetisLink.

> **Ontvangstniveau van de radio's.** Sinds 2.14.2 zet de server de ontvangstversterking van elke radio zelf, zodat de desktop, de telefoon, de niveaubalken en de opnames allemaal hetzelfde horen. Op het serverscherm, onder *Configured devices*, heeft elke radio een rij **Yaesu N ontvangstversterking** met een schuif in dB en de knop **Niveau afstemmen**: stem de radio af op een station, laat een client naar die radio luisteren en druk op de knop. De server luistert drie seconden en zet de versterking zo dat de pieken op -10 dB uitkomen, waar het geluid van de radiosoftware binnenkomt. Met de schuif stel je fijn bij; **Standaard** zet de waarde voor het model van de radio terug. De versterking hoort bij de server, omdat Windows en Linux dezelfde radio op een ander niveau leveren.
>
> Laat de eigen geluidsbewerking van het besturingssysteem op de standaard en laat ThetisLink het niveau zetten. De instellingen in de radio die helpen: de FT-991A op **107 SSB OUT LEVEL** **100**, en hetzelfde voor de andere modes die je gebruikt (**046** AM, **075** FM, **073** DATA, **054** CW, **099** RTTY); voor de FTX-1 in de serverinstellingen **FTX-1-audio** op de ontvanger waar je naar luistert (*Ontvanger 1 (links)* of *Ontvanger 2 (rechts)*) in plaats van *Beide gemengd*, want mengen kost 6 dB.

> **Twee identiek benoemde audio-apparaten.** Twee gelijke radio's (bijv. 2× FT-991A) melden hun USB-audio met **dezelfde** naam ("USB Audio CODEC"). Voeg dan een **`#N`-achtervoegsel** toe aan de audio-naam om het N-de (1-based) apparaat te kiezen: `yaesu_audio=USB Audio CODEC#1` voor radio 1, `yaesu2_audio=USB Audio CODEC#2` voor radio 2. Zonder `#N` = het eerste apparaat (ongewijzigd gedrag). Krijgt Windows ze al onderscheidende namen (vaak een prefix als "2- USB Audio CODEC"), gebruik dan gewoon die naam zonder `#`. De server-startup-log toont onder `Available audio input devices (N): [...]` hoe de apparaten heten.

### 2.4 Firewall

Bij eerste start vraagt Windows Firewall om toestemming. Sta **privaatnetwerk** toe.

De ThetisLink Server luistert op **UDP poort 4580** (QUIC). Via de relay is er geen inkomende poort nodig; de server maakt dan alleen uitgaande verbindingen (TCP en UDP 443). Als de firewall-melding niet verschijnt:

1. Windows Defender Firewall -> Geavanceerde instellingen
2. Binnenkomende regel -> Nieuwe regel -> Programma
3. Selecteer `ThetisLink-Server.exe`
4. Toestaan op privaatnetwerk

### 2.5 Windows Defender uitsluiting

Windows Defender scant `ThetisLink-Server.exe` continu omdat het een onbekend programma is. Dit kost onnodig processing power. Sluit de map uit van real-time scanning:

1. Windows Beveiliging -> Virus- en bedreigingsbeveiliging -> Instellingen beheren
2. Scroll naar **Uitsluitingen** -> Uitsluitingen toevoegen of verwijderen
3. Voeg een **Mapuitsluiting** toe voor de map waarin `ThetisLink-Server.exe` staat

### 2.6 Wachtwoord en 2FA

Een wachtwoord is **verplicht**. De ThetisLink Server start niet zonder een geldig wachtwoord (minimaal 8 tekens, letters en cijfers), ook niet met opdrachtregelargumenten. Stel het wachtwoord in via de ThetisLink Server GUI onder **Security**. ThetisLink Clients moeten hetzelfde wachtwoord invoeren om te verbinden.

De authenticatie gebruikt HMAC-SHA256 challenge-response: het wachtwoord wordt nooit over het netwerk verstuurd. Brute-force bescherming is ingebouwd per ThetisLink Client.

**2FA (optioneel, aanbevolen):** Onder het wachtwoord staat een **2FA (TOTP)** checkbox. Bij het inschakelen verschijnt een QR code. Scan deze met een authenticator app (Google Authenticator, Authy, Microsoft Authenticator, etc.). Na het scannen genereert de app elke 30 seconden een 6-cijferige code.

Bij het verbinden voert de ThetisLink Client eerst het wachtwoord in, waarna een tweede invoerveld verschijnt voor de 6-cijferige 2FA code. Zonder de code is verbinden niet mogelijk.

### 2.7 Configuratiebestand

Alle instellingen komen in `thetislink-server.conf` naast de exe. Dat bestand verschijnt pas wanneer je op **Save & Start** klikt; klik daar opnieuw op om latere wijzigingen te bewaren.

---

### 2.8 Opslaan en starten

Dit is de stap die de server daadwerkelijk aanzet, en tot hier is er nog niets weggeschreven.

1. Vul bij **2.6** een wachtwoord in. Zonder wachtwoord start de server niet en weigert hij elke client.
2. Klik op **Save & Start**.

Nu pas verschijnt `thetislink-server.conf` naast de exe, en pas nu accepteert de server verbindingen. Heb je alleen op het exe-bestand gedubbelklikt, dan staat de server klaar maar draait hij niet: ga dus niet naar stap 3 voor je dit gedaan hebt.

Latere wijzigingen in de serverinstellingen bewaar je met opnieuw **Save & Start**.

### 2.9 Server en client op Linux (download sinds v2.14.1, in ontwikkeling)

De server en de desktopclient draaien ook op Linux. Sinds v2.14.1 staat er per architectuur een pakket naast de ZIP op de
Releases-pagina: `ThetisLink-2.15.0-linux-x86_64.tar.gz` voor een pc en `ThetisLink-2.15.0-linux-aarch64.tar.gz` voor
64-bit ARM, zoals een Raspberry Pi 4 of 5 met het 64-bit systeem (`uname -m` zegt `aarch64`; op een 32-bit systeem
starten de programma's niet). Ze hebben glibc 2.35 of nieuwer nodig: Ubuntu 22.04, Debian 12, Raspberry Pi OS 12 (64-bit)
of nieuwer. Download het pakket met de browser op die machine zelf, of kopieer het erheen.

```
tar xzf ThetisLink-2.15.0-linux-aarch64.tar.gz
cd ThetisLink-2.15.0-linux-aarch64
./ThetisLink-Server
```

Pak het uit op een plek waar je mag schrijven: elk programma bewaart zijn instellingen in een bestand naast zichzelf. De
server zonder opties opent zijn instellingenvenster (2.4 tot en met 2.8 gelden net als op Windows), dus de eerste start
heeft een scherm nodig (X11 of Wayland); de client altijd. Gestart met opties (`--tci <host:poort>`, zonder venster)
neemt de server zijn instellingen van de opdrachtregel en gebruikt uit zijn bewaarde bestand alleen het wachtwoord,
de 2FA-sleutel en de relay; wil je draaien met wat je in het venster hebt ingesteld, start hem dan zonder opties. Seriële poorten (radio, versterker, rotor) zijn alleen open
voor de groep `dialout`: `sudo usermod -aG dialout $USER`, en daarna opnieuw inloggen. De `README.txt` in het pakket
noemt de bibliotheken die de programma's gebruiken; een desktop-Linux heeft ze allemaal. Een bedieningspaneel
(MasterHub, Streonor S6 Mini, Stream Dock N4 Pro) aan de desktopclient heeft eenmalig een udev-regel nodig; de
`README.txt` geeft hem.

Je kunt ze ook zelf bouwen uit de broncode (die staat in de publieke repository, zie de README) met Rust:
`cargo build --release --bin ThetisLink-Server --bin ThetisLink-Client`. Daarvoor zijn onder meer nodig: `pkg-config`,
een C-compiler en de ontwikkelpakketten van ALSA en libudev; Opus via `pkg-config`, of anders bouwt hij die
zelf en dan is ook CMake nodig. Op een kale machine is deze lijst niet nagelopen.

De releases worden gebouwd met Rust 1.93.1. `tools/build-linux.sh` in de publieke repository bouwt zoals de releases
gebouwd worden: Opus altijd uit zijn eigen bron, en met controles op wat eruit komt. Bovenaan staat wat hij nodig heeft.

Thetis draait niet op Linux. Op Linux werkt de server samen met **hpsdr-rs** (dat kan ook op Windows), een TCI-server voor HPSDR-radio's van een
andere maker. hpsdr-rs werkt stabiel met ThetisLink vanaf versie 0.19.0: ontvangen, zenden, het spectrum, het volume en
de bediening van de radio. Niet alles wat ThetisLink met Thetis kan, kan al met hpsdr-rs.
hpsdr-rs meldt één zendprofiel (`Default`), dus er is niets te kiezen: de klank van je
zendsignaal (EQ, compressor) stel je in hpsdr-rs zelf in. Het volume van RX2 beantwoordt hij niet.

Wat anders is dan op Windows:

- Herstarten en uitzetten van de pc op afstand worden geweigerd, met een regel in de log.
- Een stop van het systeem (SIGTERM, SIGINT, SIGHUP, bijvoorbeeld van systemd) sluit het venster van de server zoals
  zijn sluitknop dat doet: de PTT wordt losgelaten en de radio's worden teruggezet (v2.15.0). Een server die met opties is gestart heeft geen
  venster; die doet hetzelfde bij een SIGTERM (`systemctl stop`) of Ctrl+C, maar niet bij een SIGHUP.
- Seriële poorten staan in de lijst onder hun vaste naam uit `/dev/serial/by-id`, zodat ze na een herstart dezelfde
  blijven.
- Thetis opzoeken en starten gebeurt alleen op Windows.

## Stap 3: ThetisLink Desktop Client installeren (Windows)

> De ThetisLink Desktop Client is er voor Windows, en sinds v2.14.1 als Linux-pakket (zie 2.9, nog in ontwikkeling). Een macOS build (Intel) is experimenteel getest maar niet opgenomen in de distributie.

### 3.1 Installatie

Kopieer `ThetisLink-Client.exe` naar een map op de Desktop Client-PC. Geen installatie nodig.

### 3.2 Eerste keer starten: begeleide setup-wizard

Bij de allereerste start toont ThetisLink een 4-stappen **setup-wizard**. Volgende starts skippen de wizard automatisch en komen direct in de normale UI.

1. **Vind de server.** Servers op dezelfde WiFi/LAN verschijnen automatisch in een "Found"-dropdown (mDNS / Bonjour). Kies de jouwe of typ het adres handmatig als `<server-IP>:4580` (bijv. `192.168.1.2:4580`).
2. **Vul het wachtwoord in** (zie stap 2.6). Een "Show"-vinkje toont het wachtwoord in klare tekst.
3. **2FA-code**: alleen wanneer de server het vraagt. Vul de 6-cijferige code uit je authenticator-app in.
4. **Verbonden.** Klik *Done* om naar de normale UI te gaan.

Bij een fout toont ThetisLink een specifieke melding (bv. "Wrong password", "Server name not found", "Thetis is not running on the server PC") en stuurt je terug naar de juiste stap. Rechtsboven kun je **Skip wizard** klikken om direct naar het handmatige connect-formulier te gaan.

Als ThetisLink Server en Desktop Client op dezelfde PC draaien: gebruik `127.0.0.1:4580`.

> Bij de eerste verbinding kan het aan beide zijden even duren voordat alles is opgestart: de Server moet de TCI-verbinding met Thetis opbouwen en alle externe apparaten initialiseren. Dit is eenmalig; bij volgende verbindingen gaat het direct.

De wizard kun je altijd opnieuw starten via de **Wizard**-knop op de Server-tab.

### 3.3 Configuratie

Instellingen worden automatisch opgeslagen in `thetislink-client.conf` naast de exe:
- Server adres, volumes, TX gain, AGC
- Spectrum instellingen (ref, range, zoom, contrast per band)
- Band memories
- TX profielen
- MIDI mappings
- `language=en`, `nl`, `de` of `fr`: de taal van de hele gebruikersinterface (een eerste start neemt de taal van het systeem als het een van deze is, anders en)
- `successful_connects=N`: first-run wizard teller. De wizard verschijnt zodra dit `0` is of ontbreekt. Verwijder deze regel (of zet hem op `0`) om de wizard bij de volgende start te forceren.

### 3.4 Server-tab: serverstatus in één oogopslag

De Server-tab in de client toont live verbindingsstatus, audio-niveau-balken per kanaal, en een **Wizard**-knop (klein, rechtsboven in de Server-adres rij) om de setup-wizard opnieuw te starten zonder config te wissen.

Als de server zelf op de Thetis-PC draait, heeft zijn venster twee tabs: **Status** (compact server-state paneel: bind-adres, Thetis TCI-link, actieve clients met RTT/loss/jitter, audio-routing chips, recente connect-pogingen, geconfigureerde apparaten) en **Logs**. Het Status-paneel is de snelste manier om support-vragen te beantwoorden zoals *"luistert de server?"* of *"is mijn connect-poging aangekomen?"*: een screenshot ervan dekt meestal 80% van de diagnose.

---

## Stap 4: ThetisLink Android Client installeren

### 4.1 APK installeren

> **Je toestel moet 64-bits zijn (arm64).** Krijg je bij het installeren "app
> niet geinstalleerd" of "niet compatibel met dit apparaat", dan is dat de
> oorzaak: de app bevat alleen een 64-bits bibliotheek. Sinds v2.12.0 weigert
> Android de installatie meteen; daarvoor installeerde hij wel en viel de app bij
> de eerste tik om, zonder iets bruikbaars te melden. Wat je toestel is, staat in
> Instellingen bij de processor- of systeeminformatie.

**Via bestandsbeheer:**
1. Kopieer `ThetisLink-2.15.0.apk` naar je telefoon (USB, e-mail, of cloud)
2. Open het APK-bestand op de telefoon
3. Sta "Installeren van onbekende bronnen" toe als gevraagd
4. Installeer

**Via ADB** (met USB-debugging ingeschakeld):
```
adb install ThetisLink-2.15.0.apk
```

### 4.2 Verbinden: begeleide setup-wizard

De Android-app toont bij de eerste start dezelfde 4-stappen **setup-wizard** (Vind server → Wachtwoord → 2FA → Verbonden). Op hetzelfde WiFi-netwerk wordt de Server automatisch gevonden via mDNS (Bonjour) en verschijnt in een *Choose discovered server*-dropdown: geen IP-typewerk nodig. De system back-button gaat naar de vorige wizard-stap; op stap 1 vraagt hij of je naar het handmatige formulier wilt overslaan.

Volgende starts gaan direct naar de normale UI. Om de wizard later opnieuw te starten: tik op de **Wizard**-knop op het Radio-scherm (naast *Settings / MIDI / About*).

Sta microfoontoegang toe als daarom wordt gevraagd bij de eerste start.

### 4.3 Bluetooth headset

De ThetisLink Android Client detecteert automatisch aangesloten Bluetooth headsets. Na het koppelen van een BT headset wordt deze automatisch gebruikt voor audio in/uit.

### 4.4 Bluetooth PTT knop

Er zijn twee soorten, en ze worden verschillend ingesteld.

**Een BLE-zendknop (YPC21 / PTT-Z01 en dezelfde klasse), aanbevolen.** Koppel deze **niet** in de Bluetooth-instellingen van Android: ThetisLink maakt de verbinding zelf. Open in de app **Instellingen > BT-zendknop**, tik op **Knop kiezen**, en druk de knop een keer in om hem wakker te maken zodat hij in de lijst verschijnt. Daarna verbindt de app uit zichzelf opnieuw, ook nadat de knop buiten bereik is geweest of de Bluetooth van de telefoon uit heeft gestaan. Omdat ThetisLink de verbinding zelf vasthoudt en niet het aanraaksysteem, werkt de knop ook met het scherm op slot, en raakt hij buiten bereik dan wordt de zender losgelaten in plaats van aan gelaten. Vereist Android 12 of nieuwer.

**Een shutter-knop (bijv. ZL-01).** Die meldt zich bij Android als een externe een-knops aanraakapparaat. Koppel hem in de Bluetooth-instellingen van Android; ThetisLink herkent de druk dan als PTT. Deze soort werkt alleen met een wakker scherm: Android levert aanraak-events alleen af aan een scherm dat aan staat.

---

## Bediening

Na een succesvolle verbinding is ThetisLink klaar voor gebruik. Zie de **Gebruikershandleiding** (`User-Manual.md`) voor:

- Audio, PTT en frequentie-instelling
- Spectrum en waterval bediening
- Externe apparaten (Amplitec, UltraBeam, SPE, RF2K, Yaesu, Rotor)
- MIDI controller configuratie
- Diversity ontvangst en DX Cluster
- Macro's en naamconventies

---

## Netwerk

### Discovery binnen lokaal netwerk (mDNS)

Clients op dezelfde WiFi/LAN vinden de server automatisch via mDNS
(Bonjour / Avahi): geen IP-adres intypen nodig. De "Found:"-dropdown
in de desktop-client en de "Choose discovered server"-lijst in de
Android-app vullen zichzelf binnen ~1 seconde na het openen van het
connect-scherm.

Draai je **meerdere ThetisLink-servers** op hetzelfde netwerk? Zet dan
een leesbare naam in `thetislink-server.conf` zodat de dropdown ze van
elkaar onderscheidt:

```
friendly_name=Shack PC
```

Zonder `friendly_name` wordt de OS-hostname als label gebruikt.
Handmatige IP-invoer blijft beschikbaar voor cross-subnet, VPN en
internet-scenario's waar mDNS niet doorheen komt.

De Android-app heeft de permissie `CHANGE_WIFI_MULTICAST_STATE` nodig
voor mDNS-scanning. Dit is een *normal* Android-permissie die
automatisch bij installatie wordt verleend: geen runtime-prompt.

### Bandbreedte

| Situatie | Bandbreedte |
|---------|-------------|
| Audio alleen | ~50 kbps |
| Audio + spectrum | ~500 kbps |

### Latency

Hoe lager de netwerklatency, hoe beter de ervaring: met name voor PTT en audio.

| Netwerk | Verwachting |
|---------|------------|
| LAN / WiFi thuis | Uitstekend (< 5 ms) |
| 4G/5G mobiel | Goed (adaptieve jitter buffer past zich aan) |
| Internet met port forwarding (D) of rechtstreeks via de relay gevonden (D+R) | Goed, afhankelijk van route |
| Via de relay (R) | Goed; een omweg via de VPS |
| Via de relay over TCP (R (TCP)) | Bruikbaar; meer vertraging, af en toe een hik |

### Gebruik via internet (port forwarding)

Om ThetisLink van buitenshuis te gebruiken moet je router het verkeer doorsturen naar de ThetisLink Server PC:

1. Log in op je router (meestal `192.168.1.1` of `192.168.178.1` in de browser)
2. Zoek de **port forwarding** instelling (soms "NAT", "virtuele server" of "poort doorsturen" genoemd)
3. Maak een regel aan:
   - **Protocol:** UDP
   - **Externe poort:** 4580
   - **Interne poort:** 4580
   - **Intern IP-adres:** het IP van de ThetisLink Server PC (bijv. `192.168.1.2`)
4. Sla op en herstart de router indien nodig

In de ThetisLink Client gebruik je dan je **publieke IP-adres** als ThetisLink Server-adres. Je publieke IP vind je op bijv. whatismyip.com. Bij een wisselend IP-adres kun je een DynDNS dienst gebruiken (bijv. No-IP, DuckDNS) zodat je altijd via dezelfde naam verbindt.

> **Beveiliging:** Het wachtwoord is altijd verplicht (zie stap 2.6). Bij gebruik via internet wordt 2FA (TOTP) sterk aanbevolen als extra beveiligingslaag. Overweeg als alternatief een VPN-oplossing (bijv. WireGuard) waarmee de ThetisLink Server PC niet direct aan internet wordt blootgesteld.

### Gebruik via internet met de relay (v2.4.0, aanbevolen bij CGNAT / geen port-forward)

Port forwarding werkt alleen als je een eigen publiek IP-adres hebt en je router kunt aanpassen. Heb je **CGNAT** (veel glasvezel- en 4G/5G-providers geven geen publiek IP) of geen toegang tot de router, gebruik dan de **relay**. Zowel de server (station) als de client verbinden dan **uitgaand** met een relay-server op een VPS: er hoeft niets ingekomen doorgestuurd te worden. Zie de gebruikershandleiding, sectie [Internet-remote via relay], voor de werking; hieronder de setup-stappen.

> **De relay proberen zonder zelf te hosten?** Voor de eerste gebruikers die de relay willen uitproberen kan PA3GHM je (op verzoek en zolang er plek is) tijdelijk toevoegen aan een testrelay. Let op: dit is een **tijdelijke server met een beperkt aantal plekken**, dus zonder garantie op beschikbaarheid of continuïteit. Vraag het aan PA3GHM via **pa3ghm@gmail.com** of [QRZ.com](https://www.qrz.com/db/PA3GHM): een nee is een geldig antwoord, en PA3GHM mag ook besluiten ermee te stoppen. Wil je hem zelf hosten, volg dan de stappen hieronder.

**A. Relay hosten (eenmalig, op een VPS)**

De relay is geen kant-en-klare download maar broncode + Docker. Op een Linux-VPS met Docker:

1. Zet de relay-bron op de VPS (clone de repo of pak de `thetislink-relay-source.tar.gz` uit).
2. Kopieer `.env.example` naar `.env` en vul in: een **stationsleutel** (de token die het station en de client delen) en je **domeinnaam** voor Caddy/TLS.
3. Start: `docker compose up -d --build`. Dat start de relay en Caddy; Caddy regelt automatisch een TLS-certificaat voor je domein. Het beheerderswachtwoord voor het dashboard zet je één keer in de container (`set-admin-password`, zie `DEPLOY-wss.md`).
4. De relay luistert dan op **poort 443**: TCP voor wss (aanmelden, chat, en de noodroute als UDP geblokkeerd is) en UDP voor de QUIC-verbinding zelf.

> Het volledige VPS-recept (domein, Caddy, poorten, updaten) staat in `thetislink-relay/DEPLOY-wss.md`. Het `.env`-bestand bevat geheimen en mag **nooit** publiek of in een repository komen.

**A2. Chat en probleem melden erbij (optioneel, sinds v2.9.0)**

Naast de relay kan een tweede container draaien met de chat en de meldingenpostbus.
Die is niet nodig om de relay te laten werken: zonder de chatdienst zien clients
geen chatknop en werkt al het andere gewoon. De bron staat in `thetislink-chat/`
en hij hoort in dezelfde `docker-compose.yml` als de relay, zodat een chat-update
de relay niet raakt.

Om hem te draaien: kloon de repository (het bronpakket van de relay heeft de chat niet), haal in `.env` het
hekje weg voor `COMPOSE_PROFILES=chat` en zet `THETISLINK_CHAT_KEYS` op een lange willekeurige sleutel; daarna
`docker compose up -d --build`. Omdat de relay dan ook de chatsleutel krijgt, maakt compose de relaycontainer één
keer opnieuw: stations en clients vallen een paar seconden weg en verbinden vanzelf opnieuw. Wil je hem niet
draaien, sla dit dan over: zonder het profiel start de chat niet.

De chat later weer uitzetten: `docker compose stop thetislink-chat` en `docker compose rm -f thetislink-chat`, haal
`COMPOSE_PROFILES=chat` en `THETISLINK_CHAT_KEYS` weer uit `.env` (met de sleutel erin blijft de relay een chat
aanbieden) en draai `docker compose up -d`; ook dan start de relay één keer opnieuw.


**B. Station (ThetisLink Server) op de relay zetten**

In de server-settings-GUI, blok **"Relay"**:

1. Vink **"Enable outbound relay monitor"** aan.
2. **Relay URL:** het adres van je relay (bijv. `wss://relay.jouwdomein.nl`, via Caddy).
3. **Station name:** een naam voor dit station (bijv. `thuis`): client en station moeten exact dezelfde naam gebruiken.
4. **Relay token:** de stationsleutel uit de relay-`.env`.
5. Herstart de server; het **"Relay:"**-veld in het status-paneel toont de verbindingsstatus.
6. Optioneel: zet **"Rechtstreeks verbinden toestaan"** uit als iedereen via de relay moet binnenkomen (je thuisadres blijft dan buiten zicht van gasten).

**C. Client op de relay zetten**

In de desktop-client, Server-tab, uitklapblok **"Relay connection"**:

1. Vink **"Connect via relay"** aan.
2. **Relay URL:** hetzelfde relay-adres als bij het station.
3. **Station name:** exact dezelfde stationnaam als bij het station.
4. **Token:** dezelfde stationsleutel.
5. Herstart de client. Op Android staan dezelfde velden in de instellingen.

Zolang station en client met dezelfde naam en token bij de relay ingelogd zijn, bedien je alles als bij een directe verbinding. De app toont welke weg de verbinding neemt (R, D+R, L+R, ...). Laat je netwerk geen UDP door, dan gaat de verbinding vanzelf over een noodroute via TCP (R (TCP)): zie de gebruikershandleiding.

**D. Relay-dashboard (beheer)**

Het beheerderswachtwoord (gezet met `set-admin-password`, zie A) geeft toegang tot het web-dashboard van de relay (achter TLS): apparaat-/stationbeheer met verbruik/quota per device, en een **"Backup DB"**-knop om een consistente database-kopie te downloaden.

---

## Problemen oplossen (installatie en verbinding)

| Probleem | Oplossing |
|----------|-----------|
| Geen audio na connect | Controleer of de Thetis TCI Server actief is (Setup -> Serial/Network/Midi CAT -> Network) en het Bind IP:Port veld op `0.0.0.0:40001` of `127.0.0.1:40001` staat |
| Frequentie verandert niet | Controleer of de Thetis TCI Server aan staat (Setup -> Serial/Network/Midi CAT -> Network, poort 40001) en dat het adres in de ThetisLink Server GUI overeenkomt (default `ws://127.0.0.1:40001`) |
| ThetisLink Client kan niet verbinden | Firewall blokkeert UDP 4580: controleer firewall-regels op de ThetisLink Server PC. Draaien server en client dezelfde versie? Een programma van vóór 2.13 verbindt niet met 2.13 en meldt alleen "Server niet bereikbaar" |
| Disconnect na paar seconden | Instabiel WiFi of firewall blokkade. Check loss% onderaan de ThetisLink Client |
| Spectrum toont niets | Thetis TCI Server moet actief zijn. Controleer ook de TCI-poort in de ThetisLink Server GUI |
| Externe apparaten reageren niet | Check COM-poort instelling in de ThetisLink Server GUI en of het apparaat aan staat |
| Rotor offline | Check IP:poort in de ThetisLink Server GUI. Visual Rotor software mag niet tegelijk draaien |
| Yaesu reageert niet | Check COM-poort in de ThetisLink Server GUI. Zorg dat geen ander programma de COM-poort gebruikt |
| Yaesu-ruis zakt weg / compressie-artifacten | Schakel Windows "audio-verbeteringen" uit op het USB-opname-apparaat van de radio (`mmsys.cpl` → Opname → Eigenschappen → Verbeteringen → alles uitschakelen). Zie §2.3 |
| APK installeert niet | Sta "onbekende bronnen" toe in Android-instellingen |

Voor problemen tijdens het gebruik, zie de Gebruikershandleiding (`User-Manual.md`).

---

## Remote beheer (headless ThetisLink Server PC setup)

Voor een onbemande Thetis + ThetisLink Server PC die op afstand beheerd wordt via ThetisLink.

> **Let op:** Automatisch inloggen zonder wachtwoord is alleen verantwoord als de PC fysiek beveiligd is (bijv. in een afgesloten shack) en bij voorkeur op een apart netwerksegment staat. Doe dit niet op een PC die publiek toegankelijk is of op een gedeeld netwerk zonder vertrouwen.

### Automatisch inloggen (zonder wachtwoord)

1. Open PowerShell als Administrator:
   ```powershell
   reg add "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\PasswordLess\Device" /v DevicePasswordLessBuildVersion /t REG_DWORD /d 0 /f
   ```
2. Run `netplwiz` (Win+R -> `netplwiz`)
3. Vink **"Users must enter a user name and password to use this computer"** UIT -> OK
4. Voer je **account wachtwoord** in (twee keer): **niet** je PIN!
   - Bij een Microsoft account: je Microsoft wachtwoord
   - Bij een domeinaccount: je domein wachtwoord
   - De Windows Hello PIN werkt hier niet

**Let op:** als er na deze stap twee identieke gebruikers op het inlogscherm verschijnen, open `netplwiz` opnieuw, selecteer de dubbele en klik Remove.

### ThetisLink Server automatisch starten

Leg een snelkoppeling naar `ThetisLink-Server.exe` in de Startup map:
```
Win+R -> shell:startup -> plak snelkoppeling
```

### Remote reboot en shutdown via ThetisLink

In de Server-tab van de client zit de knop **Remote Reboot / Shutdown**. Beide keuzes werken op de **Windows-PC waarop de ThetisLink Server draait**: niet op de ThetisLink Server zelf en niet op Thetis. De machine gaat echt uit of opnieuw aan, en de verbinding valt weg.

**Afsluiten werkt meteen, herstarten vraagt eenmalig voorbereiding.** Afsluiten voert de server rechtstreeks uit. Herstarten loopt via een Windows-taak die je zelf moet aanmaken. Bestaat die taak niet, dan gebeurt er bij een druk op **herstart** *niets zichtbaars*: er komt geen foutmelding en de client blijft gewoon verbonden.

#### De taak eenmalig aanmaken

Open PowerShell **als Administrator**: zonder verhoogde rechten mislukt `/ru SYSTEM` met "Access is denied":

```powershell
schtasks /create /tn "ThetisLinkReboot" /tr "shutdown /r /t 5 /f" /sc once /st 00:00 /ru SYSTEM /rl HIGHEST /f
```

| Vlag | Betekenis |
|------|-----------|
| `/tn "ThetisLinkReboot"` | De naam waarop de server zoekt. Exact zo schrijven, anders vindt hij de taak niet. |
| `/tr "shutdown /r /t 5 /f"` | Wat de taak doet: herstarten, na 5 seconden, geforceerd. |
| `/sc once /st 00:00` | Eenmalig schema. De taak loopt nooit uit zichzelf: hij wordt alleen door de server gestart. |
| `/ru SYSTEM` | Draait als SYSTEM, dus ook wanneer er niemand is ingelogd. |
| `/rl HIGHEST` | Hoogste rechten; nodig om te mogen herstarten. |
| `/f` | Overschrijft een bestaande taak met dezelfde naam zonder te vragen. |

#### Controleren dat de taak er staat

```powershell
schtasks /query /tn "ThetisLinkReboot"
```

Krijg je hier `ERROR: The system cannot find the file specified`, dan bestaat de taak niet en doet de herstart-knop niets.

Testen zonder de client: let op, hierna start de PC over 5 seconden werkelijk opnieuw op:

```powershell
schtasks /run /tn "ThetisLinkReboot"
```

Bedenk je je: `shutdown /a` binnen die vijf seconden breekt het af.

#### Wat het serverlog laat zien

Bij een herstart-verzoek schrijft de server twee regels:

```
Client requested remote reboot
schtasks exit=... stdout=... stderr=...
```

Exit-code 0 met een SUCCESS-melding betekent dat de taak is gestart. Noemt `stderr` dat het bestand niet gevonden kan worden, dan ontbreekt de taak of staat hij onder een andere naam.

#### De taak weghalen

```powershell
schtasks /delete /tn "ThetisLinkReboot" /f
```

Daarna werkt alleen afsluiten nog.

### SSH toegang (voor bestandsbeheer via WinSCP)

Installeer OpenSSH Server op de ThetisLink Server PC:

1. **Settings -> Apps -> Optional features -> Add a feature** -> zoek "OpenSSH Server" -> Install
2. Start de service (PowerShell als Administrator):
   ```powershell
   Start-Service sshd
   Set-Service -Name sshd -StartupType 'Automatic'
   ```
3. Verbind via WinSCP op poort 22 met je Windows gebruikersnaam en wachtwoord

---

## Verificatie

Controleer de integriteit van de bestanden:

**Linux/macOS/Git Bash:**
```
sha256sum -c --ignore-missing SHA256SUMS.txt
```

`SHA256SUMS.txt` noemt ook de twee Linux-pakketten, die aparte downloads zijn. `--ignore-missing` slaat ze over als je ze
niet hebt gedownload; de PowerShell-controle hieronder meldt ze dan als `MISSING`, en dat hoort zo.

**PowerShell (Windows):**
```powershell
Get-Content SHA256SUMS.txt | ForEach-Object {
    if ($_ -match '^([0-9a-f]{64}) +\*?(.+)$') {
        $expected = $Matches[1]; $file = $Matches[2]
        if (-not (Test-Path -LiteralPath $file)) { "$file MISSING"; return }
        $actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLower()
        if ($actual -eq $expected) { "$file OK" } else { "$file FAILED" }
    }
}
```


