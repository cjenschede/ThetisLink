# ThetisLink v2.15.0: Technische Referentie

## 1. Overzicht

ThetisLink is een systeem voor het op afstand bedienen van een SDR via Thetis of hpsdr-rs (elke radio die met een van beide werkt, bereikt via TCI en nooit rechtstreeks aangesproken) en van maximaal twee rechtstreeks op de server aangesloten Yaesu transceivers (FT-991A / FTX-1), via een netwerkverbinding. Wat een radio biedt is wat het SDR-programma daarvoor biedt: RX2 en diversity vragen een tweede ontvanger, en de spectrumbreedte volgt de samplerate die de radio kan leveren. Het biedt bidirectionele real-time audio streaming, PTT-bediening, DDC spectrum/waterfall display, volledige RX2/VFO-B ondersteuning, diversity, Yaesu memory channel management en radio settings editor over één versleutelde QUIC-verbinding met Opus codec.

**Versie:** v2.15.0 (gedeeld versienummer in `sdr-remote-core::VERSION`)
**Ontwikkeltaal:** Rust + Kotlin (Android UI)
**Doelplatform:** Windows 10/11 en Android 8+ (arm64); macOS (Intel/Apple Silicon) vanaf broncode, experimenteel; Linux x86_64 en aarch64 (server en desktopclient) als pakket sinds v2.14.1, in ontwikkeling
**Ontwerpprioriteit:** latency > bandbreedte > features

### Thetis compatibiliteit

ThetisLink vereist **Thetis v2.10.3.15** of nieuwer (de laatste officiële release door Richard Samphire, MW0LGE / [ramdor/Thetis](https://github.com/ramdor/Thetis)). Oudere Thetis versies ondersteunen het TCI WebSocket protocol niet volledig: met name IQ streaming en audio routing werken niet correct.

Daarnaast is er een **PA3GHM ThetisLink fork** ([cjenschede/Thetis](https://github.com/cjenschede/Thetis/tree/thetislink-tl2), branch `thetislink-tl2`) met uitbreidingen specifiek voor ThetisLink. Deze fork voegt toe:

- **Extended IQ spectrum**: tot **1536 kHz** IQ bandbreedte via TCI (standaard Thetis beperkt tot 384 kHz)
- **TCI `_ex` commando's**: CTUN, VFO sync, step attenuator, FM deviation, diversity, DDC sample rate, AGC auto, VFO swap, allemaal via TCI in plaats van CAT
- **Push-notificaties**: real-time state updates naar TCI clients bij wijzigingen in Thetis
- **Diversity auto-null**: Smart en Ultra algoritmen die server-side in Thetis draaien (DSP-snelheid)
- **BroadcastDiversityPhase/Gain**: real-time cirkelplot updates tijdens auto-null sweep

Alle uitbreidingen zitten achter de **"ThetisLink extensions"** checkbox in Setup → Network → IQ Stream. Met deze vink uit blijft het stock TCI-extensiegedrag van v2.10.3.15 behouden, op een paar fixes van fouten in standaard Thetis na, die altijd gelden (TL2-4, TL2-6, TL2-7, TL2-17, TL2-18) (de fork bevat wel een eigen build-tag, release-notes en About-metadata). De huidige ThetisLink fork build tag is **TL2-18**.

**hpsdr-rs** werkt stabiel met ThetisLink vanaf versie **0.19.0**. Niet alles wat ThetisLink met Thetis doet, is er
met hpsdr-rs: wat hpsdr-rs niet aanneemt, is grijs en stuurt niets.

De standaard IQ sample rate is 384 kHz. Met ThetisLink extensions kan de gebruiker kiezen uit: 48, 96, 192, 384, 768 of **1536 kHz**, selecteerbaar per receiver via de DDC sample rate dropdown in de client.

**Repos:**
- ThetisLink: [cjenschede/ThetisLink](https://github.com/cjenschede/ThetisLink) (publieke release repo, tag `v2.15.0`)
- Thetis fork: [cjenschede/Thetis](https://github.com/cjenschede/Thetis) (branch `thetislink-tl2`)
- Origineel Thetis: [ramdor/Thetis](https://github.com/ramdor/Thetis)

### v2.15.0 hoogtepunten

**Bedieningspanelen.** De MasterHub, de Streonor S6 Mini en de Stream Dock N4 Pro via USB HID, in de desktopclient en in
de app (USB OTG), uit één crate, `sdr-remote-surface`: de 274 radiofuncties die MIDI ook gebruikt, het paneelbestand
`thetislink-surfaces.conf` (lagen, groepen, carrousels, schermen) en wat de schermen tonen. **Poort B naar een Yaesu**
(`amplitec_b_radio`), met het eigen tunen van zijn StockCorner door de Yaesu (`amplitec_tune_watts`); waar de Tune-knop
staat reist als vlaggen in de apparatenstatus. **Twee nieuwe controls**, `Rx2StateEnable` (0xA2) en `TunePower` (0xA3,
alleen naar een client met capability-bit 8); geen nieuw pakkettype. **Linux**: SIGTERM, SIGINT en SIGHUP sluiten het
venster van de server zoals zijn sluitknop dat doet (een server met zijn venster). Een programma van 2.15.0 praat met een van 2.14.3, 2.14.2, 2.14.1, 2.14.0, 2.13.1 en
2.13.2.

### v2.14.3 hoogtepunten

**Aan/uit met hpsdr-rs.** `start;`/`stop;` gaan ook naar hpsdr-rs (nieuwer dan 0.16.0); afsluiten is een eigen
bediening, Shutdown, die alleen gaat naar radiosoftware die hem aanneemt. Op de desktop telt een vastgehouden knop alleen op zijn
klikbare deel. **Het serverrapport in delen**: `ServerReportPart`, elk deel op een eigen QUIC-stroom, gedoseerd, één rapport tegelijk per
server; het pakketformaat is dat van 2.14.2. **De relay**: grenzen vóór een hello (256 KiB per WebSocket-bericht, 64
wachtende verbindingen, een klok op de handshake), een stationsnaam met een stuurteken geweigerd; een stationsregister dat
niet opent stopt de relay; een client zonder install-id wordt in registerstand geweigerd; het dashboard noemt wat het niet
kan lezen. **De chat** hoogstens 32 verbindingen tegelijk. Relay en chat met een eigen `Cargo.lock` en SQLite 3.54.1
(`rusqlite` 0.41.1). Een programma van 2.14.3 praat met een van 2.14.2, 2.14.1, 2.14.0, 2.13.1 en 2.13.2.

### v2.14.2 hoogtepunten

**hpsdr-rs als TCI-bron.** De server herkent hpsdr-rs aan zijn `app_ex`-regel, zet de frequentie van RX2 op zijn extra
ontvanger (`vfo:1,0`), vult de TX-ring 130 ms voor het eerste antwoord van een over, en beantwoordt een TX-audiovraag
alleen zolang een ThetisLink-client de PTT heeft; de heartbeat-vlaggen `RADIO_IS_HPSDR_RS` en `RADIO_NAMED_HPSDR_RS`
laten de clients de software bij naam noemen en grijzen wat hij niet aanneemt. **Live buffers**: `BufferView` (0x3B) en
`RxBufferView` (0x3C), alleen naar een client die erom vraagt (capability-bits 6 en 7). **Tuners vanaf een client**:
live staat in het tunerpakket, instellen met `CMD_TUNE_SET`. **Ontvangstversterking per Yaesu op de server**
(`yaesu_rx_gain_db`, bit 3 van byte 10 van `YaesuPresence`). **COM-poorten terugvinden** op Windows (`port_ids`).
**Chat**: een ongelezen-teller per station op de chatdienst (`read_marks`, `POST /chat/read`); een melding zegt wat hij
van de andere kant bij zich heeft. Een programma van 2.14.2 praat met een van 2.14.1, 2.14.0, 2.13.1 en 2.13.2.

### v2.14.1 hoogtepunten

**Linux-pakketten.** `tools/build-linux.sh` bouwt de server en de desktopclient voor x86_64 (op Ubuntu 22.04) en
aarch64 (op een Raspberry Pi, in een container van hetzelfde image), en pakt ze met de licentieteksten en een README in
als `ThetisLink-<versie>-linux-<arch>.tar.gz`, op elke machine dezelfde bytes. Een release vergelijkt elk pakket met een
bouw van GitHub Actions van dezelfde commit en met een bouw van de publieke boom. glibc 2.35 of nieuwer; geen OpenSSL
(https via rustls) en geen GTK of WebKitGTK (de ingebouwde webweergave is alleen voor Windows). Een SPE-sessie zet DTR
laag na RTS laag, omdat Linux DTR hoog zet bij het openen van een poort. Niets veranderd op de draad; een
2.14.1-programma praat met een van 2.14.0, 2.13.1 en 2.13.2.

### v2.14.0 hoogtepunten

**Een TUNE die met zijn client uitgaat.** Een TUNE die een client startte, gaat uit als die client weggaat of zijn
link verliest; een TUNE telt pas als de onze als hij aan Thetis is doorgegeven. De TUNE-knop van desktop en telefoon is
één toestandsmachine (`sdr_remote_logic::tune_button`) en toont wat Thetis doet; een PA die voor de tune in standby
ging, komt pas terug na een einde dat de server bevestigde. Op een RX-only Amplitec-positie weigert de TCI-verzending
elke opdracht die de zender inschakelt, langs welke weg ook.

**Het volume op de schaal van Thetis.** De procent is de stand van Thetis (een lineaire versterking), via TCI als
`20*log10` ervan met een kwart stap erbij, 0 % is -60 dB (`volume_to_db`/`volume_from_db` in de server). 0 % is een echte waarde op beide schermen.
Het volume van Thetis' sub-ontvanger (`rx_volume:<r>,1`) telt niet als dat van RX1.

**Geluid en spectrum.** Een geluidskaart opent in haar eigen sampleformaat (`audio_stream`); een Yaesu die na de server
aangaat, volgt de rate waarop zijn kaart opende. De ijking van het spectrum tegen het S-meter leert alleen van een lege
doorlaat. **Linux:** de server en de desktopclient bouwen en draaien op Linux, alleen vanuit de broncode en in
ontwikkeling; de server werkt daar samen met hpsdr-rs als TCI-bron.
Niets veranderd op de draad; een 2.14.0-programma praat met een van 2.13.1 en 2.13.2.

### v2.13.2 hoogtepunten

**Het zendspectrum van een Yaesu** (`sdr_remote_logic::tx_tap`, `ui/tx_spectrum.rs` in de
desktopclient). De motor kopieert elk zendframe van een Yaesu waar de niveaumeter het leest, vlak
vóór de Opus-encoder, op 16 kHz, alleen zolang een spectrum getekend wordt, en met `try_lock` zodat
het zendpad nooit wacht. Het scherm doet de FFT (2048 punten): live, en het Welch-gemiddelde en de
piek van de laatste doorgang, bewaard in blokken van een seconde tot 5 minuten.

**De tuner op een MCP2221A** drukt minstens `min_press_ms` (400 ms), leest waar de gele draad na de
tune tot rust komt, en meldt Timeout bij of boven `tuned_below_v` (4,5 V); hij drukt niet als de draad
al laag staat. **Seriële apparaten** (`serial_link`): de UltraBeam en de SPE Expert openen hun poort
opnieuw na een verloren poort en vinden een apparaat dat na de server aangaat, zoals de Amplitec al
deed. Niets veranderd op de draad; een 2.13.2-programma praat met een van 2.13.1.

### v2.13.1 hoogtepunten

**Een rechtstreekse verbinding overleeft de relay.** Eindigt de relaysessie terwijl
de client een bevestigde rechtstreekse weg heeft (L+R, D+R), dan houdt de client zijn
socket en die weg, stuurt alleen nog daarover en doet geen nieuwe aanbiedingen. Hij
laat de socket los zodra de rechtstreekse weg `DIRECT_SILENCE` stil is geweest, en
neemt een nieuwe socket als de relay weer een sessie geeft. Twee verbindingssoorten,
`DirectRelayGone` en `LocalRelayGone`, dragen die toestand naar de drie schermen:
dezelfde letters, de R in het rood. Niets veranderd op de draad; een programma van
2.13.1 praat met een van 2.13.0.

**De Windows-programma's dragen hun eigen C-runtime mee** (`+crt-static`); beide
bouwpaden controleren de afgewerkte exe op een afhankelijkheid van de Visual
C++-runtime. De Yaesu-voorsprong bij zenden is 120 ms. De server neemt een benoemde
mutex (één server per pc) voordat hij zijn log opent, en meldt zich pas bij de relay als zijn
socket gebonden is. Hij zet zijn vorige log opzij als `thetislink-server.previous.log`,
en een probleemmelding neemt dat bestand ook mee, op dezelfde manier opgeschoond en
begrensd op de helft van de staart van de huidige.

**De zendketen.** De TX-gain (Thetis en beide Yaesu's) is de eerste stap van de keten,
in dB van -24 tot +30 met uit onderaan, op één schaal in de kern die desktop en
telefoon allebei gebruiken; een begrenzer op -1 dB is de laatste stap vóór de
Opus-encoder. Een opgeslagen gain houdt zijn betekenis, dus een profiel met compressor
en AGC uit klinkt als voorheen; een opgeslagen Thetis-gain onder 0,063 begint op
-24 dB. De Yaesu-EQ rekent op de opnamerate van de microfoon. Een Yaesu-EQ-profiel op
de desktop draagt de vijf banden op de eerste regel (de vorm die eerdere versies
lezen), de twintig parametrische kanalen en het vinkje Advanced op een tweede, en de
keten (compressor, attack, release, AGC) op een derde; een telefoonvoorinstelling
draagt haar vijf banden gevolgd door de keten. Een heropening van de audio tijdens een
druk opent het opnamehek en zet de afspeeldemping opnieuw.

**Yaesu-ontvangstniveaus.** De ontvangstcorrectie per radiomodel (`yaesu_rx_correction`
in de motor van de client) heeft twee tabellen: fabriek (FT-991A +10 dB, FTX-1 +24,5 dB)
en ingesteld (+6,0 dB, +2,0 dB), voor radio's die volgens de installatiegids zo staan
dat hun USB-CODEC rond -10 dBFS werkt. De serverinstelling `yaesu_rx_levels_tuned`
kiest, en reist als bit 2 van byte 10 van `YaesuPresence`; een oudere server leest als
fabriek, een oudere client negeert het bit. Beide gebruiken dan de fabriekstabel, die
ingestelde radio's veel te hard speelt (een FTX-1 ongeveer 22 dB); de installatiegids
vraagt daarom eerst de server en elke client op 2.13.1. Tussen 2.13.1-programma's: tot het eerste
aanwezigheidsbericht van een sessie gebruikt de client de ingestelde (kleine) tabel,
hooguit even te zacht, nooit te hard. Een Yaesu-opname krijgt nu dezelfde correctie als de luidspreker en de meter.

**Het spectrum.** RX1, RX2, VRX1 en VRX2 tekenen één paneel (`spectrum_view_rows` en
`spectrum_panel_view`, uit één beschrijving `SpectrumPanel`), met een veld Opvullen (0-100)
dat voor alle panelen geldt en in de clientinstellingen bewaard wordt. De pan gaat in
stappen van 1/65534 naar de server (`SpectrumPanFine`, `Rx2SpectrumPanFine`) en de
VRX-breedte in stappen van 25 Hz (`VrxSpectrumSpanFine`, `VrxSpectrumSpanFine2`), alleen
naar een server die `Capabilities::FINE_SPECTRUM_VIEW` zet; voor een oudere server houdt de
motor ze vast en stuurt hij alleen de grove. De VRX heeft een eigen AGC (`vrx-rs`,
`agc.rs`) die de AGC-stand en AGC-T van zijn ontvanger volgt: vasthouden en herstel per
stand, en een versterking die bij AGC-T ophoudt. De FFT-grootte is er één per ontvanger
en gaat alleen van een client met dat spectrum open, of één keer per opening van een VRX
die eruit gesneden wordt; de rij en de server stoppen bij `MAX_FFT_SIZE_K` (512K).
VFO-sync wordt na een nieuwe sessie niet meer opnieuw gestuurd.

### v2.13.0 hoogtepunten

**Eén versleutelde verbinding, rechtstreeks of door de relay.** Kaal UDP en de
klassieke relaytunnel zijn weg. Desktop, telefoon en server praten over één
QUIC-verbinding (quinn, TLS 1.3) op UDP: rechtstreeks op poort 4580, of door de relay
op UDP 443, waar een routelaag onder quinn elk pakket in een TLU1-kop zet en de relay
het ongelezen doorgeeft. Een pakket dat in één datagram past gaat als datagram, de
rest over een korte stream. Het wachtwoordbewijs zit vast aan de TLS-sessie
(`Binding`), en sinds deze versie bewijst ook de server dat hij het wachtwoord kent;
een server zonder bewijs wordt geweigerd (hoofdstuk 27). Wire `VERSION` blijft 3,
maar een programma van v2.12 komt niet meer tot een verbinding: het gooit een
QUIC-pakket weg en omgekeerd. Via de relay zegt de nieuwe kant het ("runs an older
version"); verder zegt niemand het.

**De verbinding zoekt zelf de kortste weg.** Na het wachtwoord prikken client en
server via de relay een gat (`PunchOffer` 0x38, `PunchReady` 0x39), en dezelfde
QUIC-verbinding gaat rechtstreeks verder (D+R); achter dezelfde router over het eigen
netwerk (L+R). Laat een netwerk geen UDP door, dan reist ze over de wss-lijn van de
relay (TCP 443) als R (TCP). De weg heeft één naam in alle programma's
(`sdr_remote_core::path::PathKind`). Op de server kan rechtstreeks verbinden uit
(`allow_direct`), alleen met een ingestelde relay.

**Een Yaesu zendt zoals Thetis.** Eén zendpad voor drie zenders: een aankomend
zendpakket gaat door één beslissing (`tx_intake`), elke zender heeft een jitterbuffer
met dezelfde regels, de PTT is de vlag op de audiopakketten, en een Yaesu begint elke
zending met 80 ms voorsprong in zijn geluidskaart. Na een stilte binnen één druk wordt
een zendbuffer geleegd, zodat oude spraak nooit een zender sleutelt.

### v2.12.0 hoogtepunten

**Een echte peddel, en hij sleutelt de radio zelf.** De desktopclient leest een
peddel rechtstreeks van een MCP2221A (GP0/GP1 de peddelcontacten, GP2 een rechte
sleutel; geen interne pull-ups, dus de weerstand is verplicht). De keyer draait op
de leesdraad, de mithoortoon klinkt lokaal en meteen, en de flanken reizen **met
hun duur** naar de server, die ze op exacte momenten afspeelt in plaats van ze
door te geven zodra ze aankomen. Doel is per reeks: Thetis via `keyer:` over TCI,
of een Yaesu via de **RTS-lijn van zijn tweede COM-poort**, dezelfde USB-kabel,
geen bedrading naar de KEY-ingang. De server zoekt die zusterpoort zelf op
(VID/PID/serienummer) en zet menu PC KEYING op RTS: `060` op de FT-991A, adres
`020114` op de FTX-1, per **model** gekozen en niet per sleuf. Wat er stond wordt
onthouden en bij het afsluiten teruggezet, en alleen als er werkelijk geschreven
is. Wire `VERSION` blijft ongewijzigd; de `loading`-byte in de radiostatus is
additief (een oudere server stuurt nul = niet aan het laden).

**Laden en zenden sluiten elkaar uit, maar alleen zenden wordt geweigerd.** Bij
het verbinden leest de server geheugenkanalen en tonen; tijdens zo'n lange lezing
kon een PTT-**uit** achter de wachtrij blijven staan. De knop van die radio toont
LADEN en de server weigert een zending. De menuscan van de FTX-1 telt daar
bewust niet in mee: die 405 waarden worden in de gaten tussen de polls gelezen,
een adres per stap, met een budget van 150 ms per batch.

**De verliesmeter meet de link.** Per stroom een venster, gepoold in plaats van
het maximum genomen, een stroom die de server stopte wordt apart gemeld in plaats
van als verlies geteld, en dubbele pakketten tellen niet als aangekomen.

### v2.11.0 hoogtepunten

**Een microfoon kan meerdere zenders bereiken, en een losgeraakte kabel laat geen
draaggolf meer achter.** Compatibel met v2.10.x: wire `VERSION` blijft ongewijzigd en
`PttDenied` houdt zijn vier bytes. Twee reservebits in de vlaggenbyte dragen nu **welke**
zender een weigering betreft (0 = niet gezegd, 1 = Thetis, 2 = radio 1, 3 = radio 2); nul is
wat elke oudere server stuurt, en de client valt dan terug op zijn oude aanname dat het over
alles gaat waar hij om vraagt. Eigendom van een zender is **per zender** geworden, dus het
bezet-teken en een weigering raken alleen die ene. De PTT-wens van de operator loopt op beide
platforms door een gedeelde regel (`ptt_intent`) met benoemde uitgangen, in plaats van per
bediening een eigen idee. Nieuw aan serverkant: verliest een radio zijn seriele poort terwijl
ThetisLink hem gekeyed had, dan wordt de zender bij het heropenen alsnog losgelaten, en blijft
de poort weg tot voorbij de TX-time-out van de radio, dan laat de server hem los zonder dat er
iets te sturen valt. Beide melden dat aan de client via dezelfde `auto_release`-teller. Staat
de time-out van de radio op nul, dan bestaat die tweede weg niet, dat is geen aanname maar de
afwezigheid van een rem.

### v2.10.0 hoogtepunten

**Een eerste start op de server claimt niets, en twee radio's van hetzelfde type blijven uit
elkaar.** Compatibel met v2.9.x: wire `VERSION` blijft ongewijzigd en er zijn geen nieuwe
control-ids. Zolang er geen `thetislink-server.conf` is start de server kaal: alle apparaten,
de tweede ontvanger en alle vensters-bij-starten uit; de taal komt dan uit de weergavetaal van
Windows (NL/DE/FR, anders Engels) en alleen dan. Drie instellingen die tot nu toe **gedeeld**
waren zijn **per slot** geworden (`yaesu_/yaesu2_ssb_switch_on_ptt`, `_memory_write_ack`,
`_audio_channel`); de oude gedeelde sleutels (waaronder `ftx1_memory_write_ack` en
`yaesu2_audio_channel`, die ondanks zijn naam de gedeelde was) zaaien bij het inlezen beide
slots. Het model van een radio wordt bij het kiezen van de COM-poort **aan de poort gevraagd**
in plaats van uit het slotnummer afgeleid; dat bepaalt het EX-menu-dialect, het opnamekanaal en
welke bediening wordt getoond. De ack-vlaggen krijgen `NO_DX_CLUSTER` (geinverteerd, dus een
oudere server blijft zich gedragen als voorheen), waarmee de client zijn spot-abonnement
opzegt. Terug naar v2.9.1 is **niet** symmetrisch: die kent de per-slot sleutels niet.

### v2.9.1 hoogtepunten

**Een gat is de codec weer, en audio uitzetten is stil.** Wire-protocol ongewijzigd t.o.v.
v2.9.0. De ruisgenerator die in v2.9.0 was meegekomen is verwijderd; wat een gat vult is de
eigen verhulling van de codec. Een stroom die wordt uitgezet reset zijn decoder (op alle zes
de kanalen en ook bij een herverbinding) zodat een later gat niet wordt gevuld met audio uit
een vorige sessie. Audio uit een radio telt mee als levensteken bij de verbindingsbewaking, wat
een station zonder Thetis-audio zijn verbinding kost. 60m staat in beide bandtabellen.

### v2.9.0 hoogtepunten

**Verhulling op elk kanaal, herstel na een netwerkwissel, en chat + probleemmelding op een
relay.** Wire `VERSION` ongewijzigd, met twee nieuwe pakkettypes voor het ophalen van het
serverlog (`0x35`, `0x36`); een oudere kant die ze niet kent vraagt er nooit om en antwoordt
er nooit op. Verhulling en foutcorrectie liepen tot dan altijd door de smalbanddecoder, ook
met breedbandaudio aan, en alleen op het eerste kanaal; sindsdien decodeert elke stroom in zijn
eigen formaat. Een telefoon die tussen WiFi en mobiel data wisselt haalt zijn audio zelf terug.
De chat is een aparte container naast de relay, met een meldknop die het log meestuurt,
geschoond, en getoond voordat het weggaat. De Android-APK is niet langer debuggable; de app
houdt in plaats daarvan zijn eigen logbestand bij.

### v2.8.0 hoogtepunten

**De gegevens van de radio staan er zodra je verbindt, één schikker voor beide applicaties, en
drie Android-fouten die in v2.7.0 zijn meegegaan.** Compatibel met v2.7.x: wire `VERSION`
blijft 3 en er zijn **geen nieuwe control-ids**; wat wijzigde is de *waarde* op twee bestaande
(`0` = lees de radio nu, `1` = de kopie van de server volstaat), zo gekozen dat oude en nieuwe
kanten in beide richtingen blijven werken. Geheugenkanalen, tonen en EX-instellingen worden
**eenmalig bij het verbinden van de radio** gelezen en door de server bewaard; een client wordt
daarna uit die kopie bediend in plaats van de radio opnieuw zijn kanalen te laten langslopen,
dat kostte ongeveer een seconde op de FT-991A en enkele op de 405 EX-waarden van de FTX-1,
waarin geen ander CAT-commando erdoor kon. Toestand bereikt clients via **één push-mechaniek**:
een verse abonnee krijgt de huidige waarde één keer, daarna alleen wijzigingen, met een trage
volledige hersturing als vangnet omdat een push niet gegarandeerd aankomt. De **vensterschikker
is nu één implementatie**, gedeeld door de desktopclient en de server-GUI in plaats van twee
kopieën die uit elkaar waren gelopen; de server-GUI krijgt daarmee de UI-schaal, het 18×18-raster
en vijf **schikgeheugens**. Op **Android** drie fouten die in de uitgebrachte v2.7.0-APK zaten:
een Yaesu bleef stil zodra je hem aanzette (het mastervolume dempt Thetis, en sinds v2.7.0 dekt
de master ook het Yaesu-pad), de geheugenlijst verdween achter het EX-menu (beide liepen door één
veld), en de EX-instellingen van de FTX-1 toonden kale nummers in plaats van namen. Verder
opgelost: de tonen verdwijnen niet meer bij elke uitlezing uit de geheugenlijst, en de
FT-991A-geheugenuitlezing komt niet meer één kanaal tekort.

### v2.7.0 hoogtepunten

**Betrouwbare VRX-audio, CTCSS/DCS vanuit de client, herbouwde audioniveaubalken, en een volbandspectrumrij die gedeeld wordt door een RX en de VRX op dezelfde DDC.** Backwards-compatible met v2.6.x: wire `VERSION` blijft 3; de toevoegingen zijn drie client→server-only `ControlId`-waarden (`YaesuCatMonitor 0x96` gereserveerd/no-op, `YaesuReadMemoryTones 0x97`, `FullSpectrumEnabled 0x98`, zie [Protocol-toevoegingen (v2.7.0)](#control-ids)). **VRX-audio start nu betrouwbaar en blijft schoon na afstemmen**: drie losse oorzaken lagen onder één symptoom; een vastgelopen DDC-midden na een gemiste push, een relay-dedupfilter dat het kanaal-id negeerde waardoor VRX1 en VRX2 elkaars frames opaten, en een herstarte stroom die voor zijn eigen duplicaat werd aangezien (de wachttijd vóór er audio kwam was precies zo lang als de vorige luistersessie). Een VRX **blijft ook binnen de DDC-band** en het spectrum tekent de rand eerlijk in plaats van stilzwijgend te herschalen. **CTCSS en DCS zijn per geheugenkanaal te lezen en te schrijven op de FT-991A** (alle 104 DCS-codes; *Tonen uitlezen* loopt de kanalen met een tone-mode langs, pauzeert en hervat een lopende scan, en keert terug naar het kanaal waar de radio stond): de FTX-1 kan lezen maar niet schrijven, want daar bestaat geen veilige CAT-route voor. De **audioniveaubalken meten de verbinding in plaats van de volumeschuif** (gemeten vóór het volume), vallen binnen een halve seconde terug naar nul als een stroom stopt, en het **Yaesu-ontvangstpad is per radiomodel geijkt** voor zowel de meter als de weergavegain (de FT-991A stond ~16 dB te hard). De **volledige DDC-spectrumrij wordt gedeeld** door het RX-venster en de VRX op dezelfde DDC: één rij per client per keten, met een vinkje om hem uit te zetten (ruwweg de helft van de spectrumbandbreedte). Fixes: een MIDI-wiel laat een Yaesu niet meer weglopen (frequentiecommando's worden samengevoegd, zoals de Thetis-VFO al deed), VRX-afstemming blijft op het stapraster tot en met de bandgrens, en de relay ziet een dood UDP-pad niet meer als hersteld. Stock Thetis v2.10.3.15 volstaat; geen fork-wijziging nodig. Vanaf deze release wordt `Cargo.lock` meegecommit en bouwen de release-builds met `--locked`, zodat de gepubliceerde binaries, de SBOM en het derde-partij-licentierapport allemaal dezelfde dependency-set beschrijven.

### v2.6.0 highlights

**Alleen UI / server-side: geen wire-protocol-wijziging (VERSION blijft 3, backwards-compatible met v2.5.x).** De vensterschikker is omgebouwd tot een **matrix-plaatser** (rasterkiezer tot 12×12, cel-schilderen met spanning, rechthoek-sleepselectie) en zit nu **óók in de server-GUI** om de eigen apparaat-vensters van de server te ordenen (multi-monitor via de geporte `window_placement`). De **server-GUI is nu meertalig** (rust-i18n, EN/NL/DE/FR, taal-picker in Settings; het Settings-scherm en de device-popouts zijn vertaald). De **analoge S-meter** is herzien naar een constante, uniform meeschalende vorm (vaste verhouding, bovenste-60%-boogzone, strak om de schaal, grotere RX/VRX). Fixes: de **991A geheugen-read breekt af bij een niet-reagerende (standby) radio** zodat een power-on-klik niet meer ~30–40 s geblokkeerd wordt, 991A/FTX-1 geheugen betrouwbaar lezen + auto-load, uitklap-secties onthouden hun stand, en RX1 "Auto ref" blijft staan over een TX-spectrum-override. Android: APK-rebuild (peak-hold-streepje op de audioniveau-bars).

### v2.5.0 highlights

**Onafhankelijke audio + spectrum per kanaal, aparte VRX-vensters met een per-monitor vensterschikker, S-meter wisselen door klikken, Yaesu op het hoofdscherm met aan/stand-by + TX-vermogen per band, een één-ontvanger-instelling, en een hoog-SWR-alarm.** Backwards-compatible met v2.4.x: wire `VERSION` blijft 3; de toevoegingen zijn twee trailing-`YaesuState`-velden (`hi_swr`, `tx_power_max`, genegeerd door oudere clients), vijf nieuwe per-client-gegate `ControlId`-waarden (`Rx1Enable 0x91`, `YaesuStateEnable`/`Yaesu2StateEnable 0x92/0x93`, `YaesuPowerOnOff`/`Yaesu2PowerOnOff 0x94/0x95`) en een `SINGLE_RECEIVER`-heartbeatvlag (zie [Protocol-toevoegingen (v2.5.0)](#protocol-toevoegingen-v250)). Elk kanaal (RX1/RX2/VRX1/VRX2/Yaesu 1-2) is nu een eigen audio- + spectrum-abonnement (een venster openen zet de data aan, sluiten zet ze uit) zodat een VRX een volledig zelfstandig kanaal is met eigen spectrum en S-meter. **VRX1/VRX2 krijgen elk een eigen venster** (voorheen één gecombineerd pop-out) en een **Vensters-schikken**-sleepraster snapt alle open vensters in een layout, toewijsbaar **per monitor**. Het **S-metertype wissel je door op de meter te klikken** en wordt per kanaal onthouden. Yaesu-radio's verschijnen op het **hoofdscherm** (inschakelen + vensterknop, aanwezigheids-gegate) met consistente **"Yaesu N: type"**-naamgeving vanaf de server; de **audio kan gedempt worden terwijl het bedieningsvenster live blijft** (aparte audio- vs. status-abonnement); de FT-991A krijgt een **aan/stand-by**-knop (CAT `PS`; de FTX-1 is alleen-label omdat zijn USB wegvalt bij uitschakelen); en de **TX-vermogensslider volgt het werkelijke maximum per band** (HF/50/144/430-maxvermogensmenu's gelezen bij verbinden, server-side afgedwongen). Een **hoog-SWR-waarschuwingstoon** klinkt voor de Yaesu-radio's (991A `RI0`, FTX-1 `RI`). Een **één-ontvanger**-serverinstelling verbergt RX2/VRX2 voor radio's met één ontvanger. Android krijgt de 991A-power-knop en een Yaesu-eerst Radio-tabblad als er geen Thetis is geconfigureerd. Geen Thetis-fork-update nodig (stock v2.10.3.15 volstaat).

### v2.4.0 highlights

**Relay v2 (lage-latency UDP-audio + automatische TCP-terugval), een beheer-dashboard, uitgebreide verbindingsmonitoring en desktop-thema's, plus een grote Yaesu- en Android-inhaalslag.** Backwards-compatible met v2.3.x: wire `VERSION` blijft 3; alle relay-toevoegingen zitten in de relay-laag en de tunnel, niet in het radio-protocol. Relay-audio + PTT lopen nu over kale UDP (voorheen wss/TCP) met automatische make-before-break UDP↔wss-terugval als een netwerk UDP blokkeert of degradeert, plus een transport-indicator op desktop en Android; UDP-sessietokens roteren over wss vóór ze verlopen. Een web-dashboard beheert stations/apparaten met verbruik/quota per device en een database-backup-knop (`VACUUM INTO`, Argon2id-login, CSRF, per-IP rate-limit, intern achter de TLS-proxy). Het **Statistics-paneel is fors uitgebreid**: per-stream jitter, jitterbuffer-diepte, packet-telling en loss voor Thetis RX / Yaesu 1-2 / VRX1-2, plus RTT, up/down-bandbreedte met een uitsplitsing per packet-type, en de live transport-indicator (desktop + Android); server-side toont het Status-paneel per client de down/up-bandbreedte uitgesplitst naar audio/spectrum/overig. Grote **Yaesu**-uitbreiding: **SSB-zenden via de USB-audio** (991A: per PTT SSB MIC SELECT=REAR + PORT SELECT=USB, hersteld bij loslaten; FTX-1: interne auto-modulatiebron ongemoeid; auto-DATA alleen FM, niet SSB; hybride per-PTT-routing + Exit), client-side **TX-compressor + AGC** per radio en een **clarifier (RIT/XIT)**; plus een grote **Android Yaesu-pariteit** (dual-radio-selector, volledig DSP-paneel, touch freq-tuning, interne ATU). **Databesparing mobiel** stopt de Thetis-RX-stream naar Yaesu-only clients en streamt Yaesu-data alleen als het venster actief is. De desktop-client krijgt kiesbare UI-thema's (Classic/Dark/Slate/Custom) en zelfherstel van off-screen-vensters. Geen Thetis-fork-update nodig (stock v2.10.3.15 volstaat).

### v2.3.0 highlights

**Synchrone AM (SAM-PLL) + AM auto-tune + TX-modulatiebandbreedte.** Backward-compatible met v2.1.x/v2.2.0: wire `VERSION` blijft 3; de nieuwe packet-/control-types (`0x2A`/`0x2B`, control `0x75`–`0x79`) zijn puur additief en capability-gated. De VRX SAM-modus is nu een echte synchrone-AM demodulator (kritisch-gedempte draaggolf-volgende PLL, ±3 kHz vangbereik); SAM auto-tune-naar-draaggolf (twee-snelheden ruisrobuuste AFC) volgt de draaggolf met de client-VFO; elke VRX heeft een onafhankelijke NB/WB/Auto audiorate. De TX-modulatiebandbreedte van de hoofdradio is instelbaar vanaf de desktop Thetis-tab (Follow RX, of onafhankelijk laag/hoog, 0–8 kHz). De Android-client is ongewijzigd (geen VRX) en een Thetis-fork-update is niet nodig (stock v2.10.3.14+ volstaat).

### v2.2.0 highlights

**Virtuele ontvangers (VRX) en een tweede Yaesu-radio (FT-991A + FTX-1).** Backward-compatible met v2.1.x: wire `VERSION` blijft 3; de nieuwe packet-types (`0x21`–`0x29`) zijn puur additief en per-client subscription-gated, dus een v2.1.x-peer ontvangt ze nooit. Server, desktop-client en Android-client dragen `VERSION = "2.2.0"`; pair met **Thetis fork PA3GHM TL2-4** voor de volledige feature-set, stock Thetis blijft ondersteund.

- **Virtuele ontvangers (VRX1/VRX2)**: twee onafhankelijke ontvangers uit de brede DDC-I/Q-stroom via een FFT-channelizer (`vrx-rs`-crate), elk met eigen frequentie, mode (USB/LSB/AM/SAM/FM), filter, high-res spectrum/waterval en S-meter in één gezamenlijk popout-venster; NB (8 kHz) / WB (16 kHz) Opus-audio; per-DDC-bucket frequentiegeheugen en state-persistentie. Zie §28 en het geïllustreerde leerboek op <https://cjenschede.github.io/ThetisLink/VRX-uitleg.html>.
- **Dual-radio (slot 1)**: een tweede Yaesu draait als onafhankelijk kanaal met autodetect-model (`ID;` → `0670` = FT-991A, `0840` = FTX-1), per-radio audio/CAT/geheugen, een `RadioInfo`-broadcast voor paneel-naamgeving, FTX-1 WIRES-X EX-menu-velden en een server-side software-squelch (alleen FM-familie). Zie §29.
- **Schakelbare RX-bandbreedte + `#N` device-index**: één schakelaar zet smal/breed RX-audio voor Thetis, de VRX-kanalen en de Yaesu-radio's samen (alleen ontvangst); een `#N`-suffix onderscheidt twee identiek benoemde USB Audio CODEC-apparaten. WAV-opnamerate schaalt automatisch mee.

### v2.1.0 highlights

**Yaesu G-1000DXC rotor via MCP2221A, opt-in wideband Thetis RX, Amplitec reconnect, RX2 filter fixes.** Backwards-compatible met v2.0.4: wire-protocol ongewijzigd; alle uitbreidingen zijn server-side en zichtbaar via bestaande Rotor/Amplitec/TCI kanalen. Server, desktop client en Android client dragen dezelfde `VERSION = "2.1.0"`; combineer met **Thetis fork PA3GHM TL2-4** voor de volledige feature-set, val terug op stock Thetis zonder veiligheidsgaranties op te geven.

- **Yaesu G-1000DXC rotor via Adafruit MCP2221A**: derde rotor-backend naast EA7HG en PstRotator. Directe aansturing van de Yaesu EXT CONTROL DIN-7 connector via een MCP2221A breakout in **5 V mode** (3V solder-jumper doorgesneden, 5V-pad gebrugd op de Adafruit onderkant). GPIO0/1 → BST82 SOT-23 low-side switches op pin 1 (R/CW) en pin 2 (L/CCW) van de Yaesu, met 100 kΩ gate-pulldown om spontane rotatie tijdens USB-reset te voorkomen. GP2 (DAC, 5-bit) → speed-pin 3 met DAC-Vref = Vdd. GP3 (ADC, 10-bit, intern Vrm = 4,096 V) ← position-pin 4 via een **1,8 kΩ + 2,2 kΩ** deler (ratio 1,818, max meting ~7,45 V: sommige G-1000DXC units overschrijden de schema-spec van 4,5 V en gaan tot ~7,3 V op pin 4 bij 450°). Server-side poll-thread combineert adaptive sample-rate (motion 30 Hz / idle 1 Hz, mediaan-filter voor 50/100 Hz ripple-onderdrukking), soft-start / soft-stop ramp (`ramp_pct_per_sec`, 1-200 %/s, default 50), GoTo deadband 1° met decel-distance-gebaseerde landing, kortste-route optie voor `max_deg > 360°` (target ± 360 wordt overwogen tegen de gemechaniseerde afstand), en een manual-mode override die de server-UI test-knoppen + speed-slider laat winnen boven de ramp-loop. Driver-instantie publiceert dezelfde `Rotor`-facade als de andere backends zodat het bestaande Rotor-window in beide clients zonder wijzigingen werkt.
- **Opt-in wideband Thetis RX audio**: checkbox in het Server-tabblad verhoogt de RX-audio sample rate boven de stock 48 kHz wanneer de Thetis-fork-extensie aanwezig is. Default uit; stock-Thetis pad blijft onveranderd. Vereist Thetis fork **PA3GHM TL2-4** voor het wideband-IQ commando.
- **Modulaire multi-tuner wizard**: `Vec<TunerConfig>` schema vervangt het oude 2-tuner-hardcoded pad. Per-slot Add via board-scan + classificatie (Tuner / Rotor / Unprogrammed) + EEPROM-write van de gekozen functie. Per-slot Rename, Delete (met server-restart) en threshold/hysterese slider. Het MCP2221A-blok in het Status-paneel is collapsible; open/dicht state persist over restart.
- **Amplitec 6/2 reconnect + offline-start**: serial-worker thread heeft een retry-loop met 5 s interval. Bij power-cycle van de Amplitec markeert de driver `connected = false` en probeert continu opnieuw te openen tot het bord terug is: zonder server-restart. Bij server-start met de Amplitec offline wordt de instance toch direct aangemaakt zodat het venster verschijnt; verbinding volgt automatisch zodra de poort beschikbaar is.
- **RX2 mode-switch filter restore**: client `handleModulation`-pad respecteert nu de server filter-band update tijdens een mode-switch (USB → CW etc.) i.p.v. de stale filter-edges van de vorige modus over te nemen.
- **RX2 spectrum filter-drag isolation**: per-channel filter-edge drag-state keys ontkoppelen RX1 en RX2; een filter-edge drag op RX2 trekt RX1's filter niet meer mee.
- **Yaesu EQ profile mic-gain persistence**: de mic-gain slider wordt nu mee opgeslagen met band/treble bij EQ-profiel save.
- **Yaesu TX resampler anti-alias**: scherpere filter-curve op de client TX resampler reduceert aliasing-artefacten in het verzonden audio.
- **Status-paneel scroll-stabiliteit**: `try_lock`-contentie op de SessionManager toonde voorheen een 1-regel "snapshot busy..." placeholder waardoor de ScrollArea-scroll-positie clampte zodra de bovenliggende sectie kromp. Snapshot-cache vangt nu lock-failures op en houdt de sectie-hoogte constant.
- **Graceful server auto-restart**: Drop-handlers op alle hardware-Arcs (Yaesu, Amplitec, Tuner, SPE, RF2K, UltraBeam) lopen nu vóór de child-process spawn zodat cpal audio-streams + TCI WebSocket netjes worden vrijgegeven. Audio op de nieuwe instance werkt direct zonder handmatige stop+start cyclus.
- **UI polish**: alle CollapsingHeader widgets vervangen door `chevron_label` met geometrische driehoek-glyph (ASCII-only, geen egui-default-font tofu). Server Settings-tab in een ScrollArea voor kleinere displays. Amplitec antenne-rename via right-click context-menu + auto-scale knoppen bij lange namen. Client frequency-digit hover blokkeert parent ScrollArea zodat mouse-wheel-edits niet de omliggende panel scrollen. Rotor-poll log-spam (per-tick `set_direction` + 5 s ADC stats) gedegradeerd naar `debug!`.
- **Hardware-noot Yaesu rotor printje**: bouwers die hetzelfde setup willen reproduceren: gebruik **1,8 kΩ + 2,2 kΩ** voor de position-feedback deler (ratio 1,818). De initiele 1,8 kΩ + 10 kΩ design (ratio 1,18) clipte boven ~365° op sommige G-1000DXC units omdat pin 4 daar boven 4,8 V uitkomt. Een 10 µF condensator parallel aan de 2,2 kΩ onderdrukt de 100 Hz netvoeding-rectifier ripple op het positie-signaal. Na elke deler-wijziging **opnieuw kalibreren** via Park CCW + Park CW: de opgeslagen `v_at_0deg` / `v_at_max_deg` waarden hangen aan de ratio.

### v2.0.4 highlights

**Bandbreedte-toolkit, preventieve TX-inhibit, power-cap, PstRotator.** Backwards-compatible met v2.0.3: wire-protocol uitsluitend additief (één nieuwe `ControlId::DxSpotsEnabled = 0x65`). Server, desktop client en Android client dragen alle dezelfde `VERSION = "2.0.4"`; combineer met **Thetis fork PA3GHM TL2-3** voor de volledige feature-set, val terug op stock Thetis zonder veiligheidsgaranties op te geven.

- **Preventieve RX-only TX-inhibit**: nieuw `rx_only_ex` TCI-commando laat ThetisLink Thetis' "Receive only" flag direct zetten op een RX-only Amplitec-A positie. MOX, spatiebalk, hardware-PTT en VOX worden aan de bron geweigerd, niet reactief teruggeflipt. Server-side state-machine handelt overname, level-maintain (echo-gegate) en teruggave af, inclusief een bootstrap-stale clear binnen ~1 ms na cap-detectie. De Thetis-fork `RXOnly` setter broadcast nu een TCI push-notify zodat externe Setup → "Receive only" toggles real-time zichtbaar zijn voor ThetisLink. De reactieve `ZZTX0` catch-all blijft de veiligheidsvloer voor stock Thetis.
- **Reactieve RF-power cap per Amplitec-positie**: `amplitec_max_w[]` per positie; de actieve PA's eigen `DriveDown` knop (SPE Expert of RF2K-S) wordt gestuurd totdat de FWD-meter onder de cap zit. Mode-multipliers SSB/CW × 1.0, AM × 0.5, FM/DIG × 0.4. Rate-limited tot één stap per seconde zodat de PA-meter kan settelen: korte CW-bursts onder dat interval kunnen de reactieve cap passeren; preventieve dekking bestaat alleen op RX-only posities. Per-PA `DriveDown` counter wordt hersteld als `DriveUp` bij switch weg van de positie. Nieuwe first-class GUI-editor in het Amplitec-tabblad vervangt file-edit workflows.
- **PstRotator UDP/XML rotor-backend**: native PstRotator-protocol naast de bestaande rotctl-TCP backend. Per-installation keuze via `rotor_backend = pstrotator`. Integer-graad AZIMUTH-commando's; AZ/EL-replies fallible geparset; offline-timeout markeert status `false`. Host-veld is een **numeriek IP-adres** (geen DNS-resolutie: `SocketAddr::parse` accepteert alleen numerieke literals).
- **Server-tab bandbreedte-monitor**: live Down (RX) en Up (TX) Kbit/s, geüpdatet elke 500 ms; de Down-regel is klikbaar om een per-`PacketType` breakdown uit te klappen die elke 5 s ververst. De monitor telt UDP application-payload bytes (header + opus/control/spectrum); de besturingssysteem-netwerkmeter leest typisch 1,5-2× hoger omdat die IP/UDP/Ethernet-headers meeneemt. Gebruik de relatieve verschillen tussen instellingen, niet het absolute getal, bij vergelijking met OS-niveau rapportage.
- **DX-cluster spot broadcast storm fix (~90 Kbit/s → ~6 Kbit/s)**: server stuurde voorheen alle gecachte spots elke equipment-tick (5 Hz); nu dedup op `(callsign, freq, mode)` en een volledige age-refresh elke 10 s. Een nieuwe per-client opt-out (`ControlId::DxSpotsEnabled = 0x65`, default AAN) laat metered-link gebruikers de stream volledig uitschakelen. Desktop-checkbox in het Server-tabblad; Android-switch in Settings. De Android opt-out reset naar AAN bij app-restart (geen preference-persistentie).
- **WebSDR favorites edit-toggle**: expliciete Edit / Done flow voor hernoemen van favorieten; commit op `lost_focus` en blijft bewaard bij reconnect.
- **Server-log cleanup**: `PowerCap state` logt nu alleen op `(pos, mode, pa_in_operate, cap)` transities (was: elke 2 s heartbeat). DX-cluster reconnect emitteert één regel per failure plus één regel op herstel (was: drie regels per backoff-cycle). Beide verminderen log-ruis tijdens lange runs zonder transitie-zichtbaarheid op te geven.

### v2.0.3 highlights

**Multi-tuner release + wire-protocol breaking change.** Wire-protocol `VERSION` u8 bumped van 2 → 3 (S-meter payload herschikt). v2.0.2 clients tegen een v2.0.3 server (of omgekeerd) krijgen een gelocaliseerde `ProtocolVersionMismatch` modal ("Server is te oud" / "Client is te oud") in plaats van garbled audio of een stille connect-fail: server stuurt een 4-byte back-channel rejection-packet `[MAGIC, VERSION, 0xFF, 0x00]` zodat de client de mismatch kan detecteren.

- **Multi-tuner runtime**: tot twee fysieke StockCorner JC-4s / JC-3s tuners parallel via Adafruit MCP2221A USB-HID breakouts (vervangt de v2.0.2 serial-port RTS/CTS aansturing). Per-tuner threshold + hysterese schuiven op de gele tune-status draad (1 MΩ + 1 MΩ deler, default 2.25 V / 0.50 V). Board scan + serial programming UI in het status-paneel. Automatische USB-reconnect met 5 s retry-interval. Inklapbaar MCP2221A-blok waarvan de open/dicht-stand persist over restart.
- **S-meter overhaul**: multi-source subscription via `rx_channel_sensors_ex` (Sig peak-hold, Avg true-mean, MaxBin), S9-frequency band shift met fork-broadcast `s9_frequency_ex` (fallback 50 MHz tegen stock), TX FWD-power blijft updaten onder Sig/MaxBin selection.
- **CTUN coupled-recenter + RX1/RX2 spectrum mirror**: beide RX-spectra blijven sync tijdens snel tunen, Auto FFT hertuned naar ~25 FPS, connect-time balancing zodat RX1 en RX2 gelijktijdig opkomen.
- **MIDI client-side VFO coalesce + auto-recenter handshake**: extreem MIDI-wheel-input vult Thetis' VFO-queue niet meer; auto-recenter ownership handshake met de Thetis-fork werkt nu ook wanneer geen ThetisLink-server actief is.
- **PA active_pa + drive-snapshot persistence**: overleven proces-kill / power-loss zonder dat de volgende `start_server()`-write nodig is.
- **Status-panel protocol version-mismatch banner**: voorheen silent, nu zichtbare regel + ringbuffer-entry.
- **Hardware-doc update**: de impedantie van de yellow-line spanningsdeler is verhoogd van 10 kΩ + 10 kΩ naar **1 MΩ + 1 MΩ** (verhouding 1:1, ×2 in spanning, ongewijzigd; alleen veel minder belasting van de JC-Control LED-keten).
- **Cleanup**: `assume_tuned` / `TUNER_DONE_ASSUMED` (state 5) / 500 ms assume-deadline pad verwijderd nu feedback-driven detection in productie betrouwbaar werkt. `tuner_port` / `tuner_enabled` legacy COM-port settings UI weg uit de Settings-tab (multi-tuner config loopt nu via het status-paneel). Oude config-keys (`tuner_assume_tuned`, `tuner_port`, `threshold_ratio`, `baseline_override`) worden stilzwijgend genegeerd zodat bestaande config-files niet breken.
- **Compliance**: vendored Rust crate `mcp2221-hal` v0.1.0 (Copyright © 2025 Rob Wells), dual-licensed `MIT OR Apache-2.0`; ThetisLink gebruikt de **MIT**-tak (Apache-2.0 niet compatible met GPL-2.0-only). Attributie in `NOTICE.md` + volledige MIT-tekst in `compliance/THIRD-PARTY-LICENSES.html` + SPDX SBOM in `compliance/sbom.spdx.json`.

### v2.0.2 highlights

Hotfix release. `TciConnection::handle_notification` logde elke `DiversityPhaseEx`, `DiversityGainEx` en `DiversityGainMultiEx` notification op INFO. Thetis pusht deze elke diversity-tick (~10-20 Hz) ongeacht of de waarde verandert, waardoor de server-log honderdduizenden identieke regels per sessie verzamelde (~650k voor een meer-uren run). De drie notification-handlers vergelijken nu de inkomende waarde met de gecachte; alleen bij een echte edge wordt INFO geëmit: onveranderde pushes gaan naar debug (onderdrukt op default log-level). State-propagatie, broadcasts en wire-protocol identiek; pure logging-niveau fix. Volledig interoperabel met v2.0.0 / v2.0.1.

### v2.0.1 highlights

De v2.0.1 release focust op de **connect-ervaring**: een nieuwe gebruiker met minder frictie van "ik heb de app geïnstalleerd" naar "ik zit te zenden" krijgen. Belangrijkste wijzigingen bovenop v2.0.0:

- **First-run connection wizard**: 4 zichtbare stappen (Vind server → Wachtwoord → 2FA → Verbonden). Volgende starts skippen de wizard automatisch.
- **mDNS local-network discovery**: `_thetislink._udp.local.` gepubliceerd door de server en gebrowst door beide clients. De "Found"-dropdown vult zichzelf op dezelfde WiFi/LAN, geen IP-typewerk meer als eerste hindernis. Falen is stil; manuele invoer blijft beschikbaar.
- **Gedifferentieerde connect-error feedback**: 9 connect-states (DnsResolutionFailed, NoUdpResponse, WrongPassword, WrongTotp, ProtocolVersionMismatch, TciUnreachable, …) elk via een gedeelde NL/EN i18n-helper. Hints zijn platform-bewust (desktop wijst naar de Thetis-tab; Android wijst naar de Power-knop in het Radio-scherm).
- **Server Status-paneel**: nieuwe tab in de server-UI met bind-adres, Thetis TCI-link, actieve clients met RTT/loss/jitter en `connected_since`, audio-routing chips per kanaal met frame-tellers, recente connect-pogingen ringbuffer (N=10) en geconfigureerde apparaten.
- **Slimme TciUnreachable hint**: de server rapporteert `THETIS_RUNNING` en `THETIS_STARTING` bits zodat de client weet of de aanwijzing "druk op Start om Thetis te starten" of "controleer TCI server in Thetis Setup" moet zijn, én de foutmelding tijdens de normale opstartperiode onderdrukken.
- **Server-side RX2 audio-filter**: multi-channel bundler respecteert nu de per-client `rx2_enabled` vink, zodat een client met RX2 uit niet langer CH2 audio binnenkrijgt (hoorbare RX2 + onnodige bandbreedte, aanwezig in v2.0.0).
- **Setup-wizard opnieuw starten**: kleine knop op de desktop Server-tab en het Android Radio-scherm om de wizard handmatig opnieuw te starten zonder config te wissen.
- **Documentatie**: Installation/Installatie secties herschreven rond de wizard, mDNS, language-toggle, `successful_connects` config-gate en de nieuwe Status/Logs split.

Wire-protocol blijft VERSION = 2; v2.0.0 clients en servers blijven volledig interoperabel met v2.0.1 (geen breaking change).

### v2.0.0 highlights

De v2.0.0 release is een grote stap ten opzichte van de v0.x-lijn. Belangrijkste wijzigingen:

- **Wire-protocol VERSION = 2**: breaking change. v0.x clients/servers werken niet met v2.0.0. Zie §5.
- **TCI als enig transport**: het CAT (TCP) pad is volledig verwijderd. Alle radio-commando's en audio gaan via TCI WebSocket :40001. Zie §9.
- **Server-side CTUN auto-recenter** (fork): wanneer CTUN aan staat en de VFO naar de rand van het zichtbare spectrum drift, toggelt de TL-server CTUN (`ZZCN`/`ZZCO` via de TCI `run_cat_ex` relay) om een recenter af te dwingen. De `auto_recenter_ex` capability is alleen advertentie. Zie §13.
- **Yaesu FT-991A auto-DFM met memory-restore**: bij PTT switcht de server tijdelijk FM → DATA-FM en bij PTT-off wordt via `MC<nnn>;` hersteld zodat memory-mode en het actieve kanaal behouden blijven. Zie §26.
- **DDC sample rate dropdown per RX**: 48/96/192/384/768/1536 kHz, selecteerbaar per ontvanger (RX1/RX2). 768 en 1536 kHz alleen met de fork. Zie §16.
- **Filter-preset push** (fork): de fork stuurt F1..VAR2/NONE over TCI; ThetisLink gebruikt dat nog niet (de clients tonen de breedte, niet de presetnaam).
- **Diversity live circle broadcast** (fork): real-time fase/gain updates tijdens Smart/Ultra auto-null sweep. Zie §22.
- **Android EQ auto-switch**: mic-profiel en BT-headset-profiel wisselen automatisch op basis van het geselecteerde output device.
- **BLE-zendknop (YPC21 / PTT-Z01-klasse)**: GATT-verbinding die de app zelf vasthoudt: scannen, verbinden, service discovery en opnieuw verbinden, zonder koppelen in Android. Verwerkt knoppen die een druk op twee kenmerken tegelijk melden. Overleeft een vergrendeld scherm; buiten bereik wordt de zender losgelaten. Android 12+.
- **ZL-01 BT remote PTT**: ondersteund als PTT-input op Android; meldt zich als externe touch-device en heeft dus een wakker scherm nodig.
- **TX meter SWR kleur-coded**: groen &lt;1:2, oranje 1:2..1:3, rood &gt;1:3.
- **DX cluster click-to-tune**: 15 px snap op het spectrum.
- **CW keyer + macros + stop**: keyer met macro-knoppen en een directe stop-knop.

---

## 2. Architectuur

ThetisLink gebruikt één enkele TCI WebSocket verbinding naar Thetis voor audio, IQ en alle radio-commando's. Met de PA3GHM fork breiden de aanvullende `_ex` commando's het oppervlak uit (CTUN auto-recenter, diversity, per-RX DDC sample rate, `rx_only_ex` preventieve TX-inhibit). Tegen zowel stock v2.10.3.15 als de fork is geen parallelle CAT-verbinding meer nodig.

```mermaid
flowchart LR
    subgraph Client["Client (laptop/telefoon)"]
        Mic[Microfoon] --> OpusEnc[Opus Encode]
        OpusDec[Opus Decode] --> Speaker[Speaker]
        UI[UI: egui / Compose]
    end
    subgraph Server["Server (PC naast Thetis)"]
        TCI["TCI WebSocket :40001"]
    end
    OpusEnc -->|"QUIC (UDP) :4580<br>Audio + PTT"| TCI
    TCI -->|"QUIC (UDP) :4580<br>Audio"| OpusDec
    TCI -->|TX_AUDIO_STREAM| Thetis[Thetis]
    Thetis -->|RX_AUDIO_STREAM| TCI
```

Audio, IQ en alle commando's lopen via die ene TCI WebSocket (RX_AUDIO_STREAM / TX_AUDIO_STREAM plus tekst-TCI commando's). ThetisLink onderhoudt geen aparte CAT-verbinding meer.

### Rechtstreeks of via de relay

Het schema hierboven is het **rechtstreekse** pad: de client opent een QUIC-verbinding
naar de server op UDP 4580. Dat werkt op een LAN, of van buitenaf met een
port-forward.

Kan geen van beide kanten een inkomende verbinding aannemen (een client op mobiele
data, een station achter CGNAT) dan melden beide kanten zich **uitgaand** aan bij een
relay (wss, TCP 443), en loopt dezelfde QUIC-verbinding door de relay (UDP 443):

```mermaid
flowchart LR
    subgraph C["Client (laptop/telefoon)"]
        CE["ClientEngine + routelaag"]
    end
    subgraph R["Relay (VPS)"]
        Room["Kamer 'stationsnaam'<br>1 station + max. 8 clients"]
    end
    subgraph S["Server (pc naast Thetis)"]
        SS["QuicServer + sessiebeheer"]
    end
    CE -->|"wss TCP :443<br>aanmelden, chat, peerberichten"| Room
    CE -->|"UDP :443<br>de QUIC-verbinding (TLU1)"| Room
    Room --> SS
    CE <-.->|"na het wachtwoord: dezelfde verbinding rechtstreeks<br>D+R (geprikt) of L+R (eigen netwerk :4580)"| SS
    SS --> Thetis["Thetis (TCI)"]
```

Twee eigenschappen zijn van belang voor de rest van dit document:

**Het radioprotocol verandert niet.** Binnen de QUIC-verbinding reizen dezelfde
pakketten als vroeger over kaal UDP; niets vanaf hoofdstuk 5 gedraagt zich anders
omdat een verbinding gerelayd is.

**De server weet niet langs welke weg een client komt.** Elke QUIC-verbinding krijgt
een synthetisch sentineladres (`198.51.100.x`), zodat het sessiebeheer, de
abonnementen en elke verzendplek een client als gewone peer behandelen.

Vindt de relay een kortere weg, dan gaat dezelfde verbinding rechtstreeks verder;
laat het netwerk geen UDP door, dan gaat ze over de wss-lijn. Zie
[hoofdstuk 30](#30-relay-afstandsbediening-over-internet).

### Client Architectuur

```mermaid
flowchart LR
    UI["SdrRemoteApp<br>(egui UI)<br>main thread"] -->|"mpsc::Sender<Command>"| Engine["ClientEngine<br>(sdr-remote-logic)<br>tokio thread"]
    Engine -->|"watch::Receiver<RadioState>"| UI
    Engine --- Audio["AudioBackend<br>ClientAudio (cpal)"]
```

De UI leest state via een `watch` channel (non-blocking borrow) en stuurt commands via een `mpsc` channel. De engine is eigenaar van alle netwerk- en audiostate. Dit maakt de business logic platform-onafhankelijk: de Android client implementeert alleen `AudioBackend` (Oboe) en de UI (Compose), de engine blijft identiek.

### Android Client Architectuur

```mermaid
flowchart LR
    Compose["Jetpack Compose<br>(Kotlin UI)<br>main thread"] -->|"connect/setPtt/etc"| Bridge["bridge.rs<br>(UniFFI FFI bridge)"]
    Bridge -->|"BridgeRadioState"| VM["SdrViewModel<br>(StateFlow)"]
    VM -->|collectAsStateWithLifecycle| Compose
    Bridge --- Engine["ClientEngine<br>(sdr-remote-logic)"]
    Engine --- Audio["AudioBackend<br>OboeAudio (AAudio)"]
    VM -->|"getState()<br>polling 33ms"| Bridge
```

**UniFFI bridge:** `sdr_remote.udl` definieert de FFI interface. `uniffi-bindgen` genereert Kotlin bindings. De bridge runt de `ClientEngine` in een tokio runtime op een achtergrond thread. UI pollt state via `getState()` op 30fps.

**Audio:** Oboe (AAudio) met `PerformanceMode::LowLatency`, `SharingMode::Exclusive`. Capture: `InputPreset::VoiceRecognition` (geen AGC/noise suppression). Playback: `Usage::Media`.

### Server Architectuur

```mermaid
flowchart TB
    PTT["PttController<br>PTT safety (timeouts, tail delay)"]
    PTT --> TCI["RadioBackend::Tci<br>TciConnection"]
    TCI --> WS["WebSocket naar Thetis :40001<br>Push-based state updates<br>Audio streams RX/TX<br>IQ streams - spectrum"]
```

---

## 3. Workspace Structuur

```
sdr-remote/
├── Cargo.toml                  # Workspace root (members hieronder)
├── Technische-Referentie.md    # Dit document
├── sdr-remote-core/            # Gedeelde library (protocol, codec, jitter, auth)
│   └── src/
│       ├── lib.rs              # Constanten (sample rates, frame sizes, poort, VERSION/BUILD)
│       ├── protocol.rs         # Packet format, ControlId, serialisatie, deserialisatie
│       ├── codec.rs            # Opus encode/decode wrapper
│       ├── jitter.rs           # Adaptieve jitter buffer
│       ├── stream.rs           # Per stroom: beide decoders, formaat, verhulling
│       ├── diagnose.rs         # Probleemmelding opschonen (denylist log / allowlist instellingen)
│       ├── conf_layout.rs      # .conf-bestanden groeperen bij het schrijven
│       ├── path.rs             # Welke weg de verbinding nu neemt (L, D, R, D+R, L+R, R (TCP))
│       ├── control_ack.rs      # Bevestigde bedieningen (volgnummer + ControlAck)
│       ├── resample.rs         # Alle audio-herbemonsteraars van server en apps
│       ├── audio_channels.rs   # Welke kanalen van de Thetis-bundel een client krijgt
│       ├── s_meter.rs          # S-waarde als tekst, voor elke meter op elk scherm
│       ├── filter_fit.rs       # Of filterranden bij een Thetis-DSP-mode passen
│       ├── rf2k_drive.rs       # RF2K-S-drivetabel per band (SSB, AM, CONT)
│       ├── rx_only_notice.rs   # De tekst bij een RX-only antennepositie
│       ├── thetis_power.rs     # Thetis aanzetten op verzoek
│       ├── cat_health.rs       # Wanneer melden dat de baudrate mogelijk fout is
│       ├── oslang.rs           # De taal bij de eerste start op een machine
│       ├── ftx1_ex_chart.rs    # FTX-1 EX-menulabels (gedeeld door desktop en telefoon)
│       ├── dev_mode.rs         # De ontwikkelstand (verborgen, met code)
│       ├── source_text.rs      # Rust-bron als tekst lezen, voor de tests
│       ├── audio_stream.rs     # Een cpal-stroom in het sampleformaat dat het apparaat vraagt
│       ├── background_fetch.rs # Een trage lijst (de audioapparaten) buiten de UI-draad opgevraagd
│       ├── band_plan.rs        # De amateurbanden met hun randen, één tabel
│       ├── device_name.rs      # Namen van geluidsapparaten zoals Windows ze geeft
│       ├── held_power.rs       # Het vermogen van een versterker, vastgehouden op het hoogste van de laatste seconden
│       ├── radio_software.rs   # De naam van de radiosoftware achter de server
│       ├── spectrum_colour.rs  # De kleuren van een spectrum en zijn waterval
│       ├── tuner_settings.rs   # De vijf instellingen van een StockCorner-tuner
│       ├── yaesu_rx_gain.rs    # De ontvangstversterking van een Yaesu, in dB
│       ├── ultrabeam.rs        # De bandknoppen van de UltraBeam, gedeeld door server en client
│       └── auth.rs             # HMAC-SHA256 authenticatie + TOTP
├── sdr-remote-logic/           # Platform-onafhankelijke client engine (geen egui)
│   └── src/
│       ├── lib.rs              # Crate root
│       ├── state.rs            # RadioState (read-only, broadcast via watch channel)
│       ├── commands.rs         # Command enum (UI → engine via mpsc channel)
│       ├── audio.rs            # AudioBackend trait + SWR-alarm beep-mixer
│       ├── engine.rs           # ClientEngine (netwerk, codec, resampling, jitter)
│       ├── eq.rs               # TX-EQ / compressor / AGC-bewerking
│       ├── rx_stream.rs        # Ontvangststroom: decoders + herbemonsteraars in een type
│       ├── roger.rs            # Roger-beep-generator
│       ├── i18n.rs             # NL/EN string-tabellen
│       ├── path_name.rs        # De verbindingsnamen zoals beide apps ze tonen
│       ├── udp_blocked.rs      # Of dit netwerk UDP naar de relay doorlaat (TCP-noodroute)
│       ├── session_intent.rs   # Wat deze client van de server vroeg, om het opnieuw te vragen
│       ├── station_notice.rs   # Meldingen over een stationstoestand die de operator blokkeert
│       ├── ptt_intent.rs       # Wat de operator van een zender vraagt (PTT)
│       ├── ptt_button.rs       # Wat een PTT-knop toont, per zender en per front-end
│       ├── ptt_denial.rs       # Een weigering van de server, zichtbaar voor de UI
│       ├── ble_ptt.rs          # Zendbeslissing voor een Bluetooth-PTT-knop
│       ├── tx_stream.rs        # Eén zendstroom naar de server per zender
│       ├── after_tx.rs         # De RX-stroom direct na het loslaten van PTT
│       ├── usb_lost.rs         # Melding: server verloor de kabel naar de radio tijdens zenden
│       ├── cw_keyer.rs         # CW-keyer: paddlecontacten in, sleutelflanken uit
│       ├── sidetone.rs         # CW-meeluistertoon
│       ├── filter_width.rs     # RX-filterbreedteknoppen
│       ├── thetis_autostart.rs # "Thetis automatisch starten": één regel voor desktop en telefoon
│       ├── thetis_streams.rs   # Thetis-stromen stoppen als de operator naar een Yaesu luistert
│       ├── loss_window.rs      # Hoeveel van het gevraagde echt aankwam
│       ├── measure.rs          # Meetstand: ruwe registratie van wat aankwam en wanneer
│       ├── wav_tx.rs           # WAV-opname afspelen naar een zender, met PTT
│       ├── band_memory.rs      # Het geheugen per band van RX1 en RX2
│       ├── buffer_view.rs      # De clientkant van de live buffers
│       ├── full_row.rs         # Of de volle-bandrij van een ontvanger van nu is
│       ├── held_fields.rs      # Velden die een voorkant even houdt nadat hij ze zelf veranderde
│       ├── nr_steps.rs         # De ruisonderdrukkingsstappen van de radiosoftware
│       ├── own_frequency.rs    # Wat hier is ingesteld en de server misschien nog niet zegt
│       ├── panel_base.rs       # Waar elke MasterHub-module op zijn basis ligt
│       ├── panel_device.rs     # De modules van de panelen zodra ze gevonden en geopend zijn
│       ├── panel_follow.rs     # Wat een paneel van de server overneemt zoals het binnenkomt
│       ├── panel_frame.rs      # Eén frame van de bedieningspanelen, voor elke voorkant
│       ├── panel_icons.rs      # De plaatjes van de gebruiker voor de toetsen
│       ├── panel_input.rs      # Wat een druk, een draai of een schuif op een paneel doet
│       ├── panel_layout.rs     # Waar elke bediening van een module staat, voor de tekening
│       ├── panel_leds.rs       # De kleuren van de LEDs van schuiven en knoppen
│       ├── panel_levels.rs     # De audioniveaus zoals een paneel ze toont
│       ├── panel_look.rs       # Wat de schermen van een paneel tonen
│       ├── panel_output.rs     # Wat naar de schermen, LEDs en instellingen van een paneel gaat
│       ├── panel_ptt.rs        # Een PTT op een paneeltoets
│       ├── panel_shown.rs      # Een druk doet wat het paneel toont
│       ├── panel_spectrum.rs   # De meter van een ontvanger op een paneelscherm
│       ├── panel_step.rs       # Een stap van een draaiende bediening
│       ├── radio_fields.rs     # Elk veld dat een paneel leest, op één plek
│       ├── radio_function.rs   # Wat een radiofunctie doet, voor elke voorkant
│       ├── radio_state.rs      # Wat een radiofunctie toont en waar hij staat
│       ├── radio_names.rs      # Hoe schermen en panelen een frequentie, band en mode noemen
│       ├── radio_software.rs   # Welke radiosoftware achter de TCI-verbinding van de server zit
│       ├── server_report.rs    # Het rapport van de server zoals het binnenkomt, in delen
│       ├── tci_window.rs       # TCI-bedieningen die een voorkant na een wijziging vasthoudt
│       ├── test_rounds.rs      # Waarden voor de toetsen van gekopieerde servervelden
│       ├── tune_button.rs      # De TUNE-knop van Thetis met zijn PA-omzeiling
│       ├── tune_key_at.rs      # Waar de Tune-knop van de StockCorner op een scherm komt
│       ├── tune_meter.rs       # De meter van Thetis terwijl de radiosoftware tunet
│       ├── tx_profile_choice.rs # Welk TX-profiel bij een microfoon hoort
│       ├── tx_tap.rs           # Een kopie van de zendketen van een Yaesu voor zijn spectrum
│       └── wav.rs              # WAV opname/afspeel-helpers
│   └── tests/
│       ├── channel_level_parity.rs # Audiotest zonder hardware: pint de zes niveau-
│       │                           # meetpunten (voor het volume, VRX-pariteit,
│       │                           # Yaesu-meter EN afspeelversterking per model, TX-piek
│       │                           # na versterking, en elk kanaal dat naar nul terugvalt)
│       └── connect_state_machine.rs # Gescripte server op loopback: verbind-/aanmeldstanden
├── sdr-remote-theme/           # Gedeeld UI-kleurpalet / theme-constanten
├── sdr-remote-layout/          # Gedeelde vensterschikker (client + server-GUI)
├── sdr-remote-surface/         # De bedieningspanelen: functies, paneelbestand, schermen (geen UI)
│   └── src/
│       ├── lib.rs              # De radiofuncties die MIDI en de panelen delen
│       ├── mapping.rs          # Het paneelbestand thetislink-surfaces.conf
│       ├── masterhub.rs        # De MasterHub: zijn modules en rapporten
│       ├── streonor.rs         # De Streonor S6 Mini
│       ├── n4pro.rs            # De Stream Dock N4 Pro
│       ├── base_place.rs       # Waar een MasterHub-module op zijn basis zit
│       ├── antenna.rs          # Welke Amplitec-poort een antenne heeft
│       ├── screen.rs           # Wat een paneelscherm toont, voordat het getekend wordt
│       └── render.rs           # De plaatjes op de schermen van een paneel
├── sdr-remote-chat/            # Gedeeld chatmodel + meldformulier (desktop egui + Android)
│   └── src/                    # model.rs (geen UI), worker.rs (HTTP), panel.rs (egui, feature)
├── vrx-rs/                     # VRX-engine: FFT-channelizer + per-VRX Opus/runtime
│   └── src/                    # channelizer.rs, agc.rs, opus.rs, runtime.rs, config.rs, wav.rs
├── sdr-remote-relay/           # Relay-client-library: aanmelden over wss, sessie, herhaalladder (in server + client)
├── sdr-remote-quic/            # De versleutelde verbinding: QUIC (quinn, TLS 1.3), rechtstreeks of via de relay
│   └── src/
│       ├── lib.rs              # QuicServer/QuicClient, sentineladressen, Binding voor het wachtwoordbewijs
│       ├── route.rs            # Routelaag onder quinn: QUIC in TLU1 via de relay, of in TLT1 over wss
│       ├── punch.rs            # Gaten prikken na het wachtwoord (D+R) en het eigen netwerk (L+R)
│       └── testing.rs          # Een relay voor de tests
├── thetislink-relay/           # Self-hosted VPS-relay-binary
│   └── src/                    # main.rs (forwarder), admin_api.rs, store.rs (SQLite)
├── thetislink-chat/            # Chatdienst + meldingenpostbus (eigen container náást de relay)
│   └── src/                    # routes.rs, postbox.rs, store.rs, admin_page.rs, ticket.rs
├── sdr-remote-server/          # Server (Windows en Linux; naast Thetis of hpsdr-rs)
│   └── src/
│       ├── main.rs             # Opstarten, argumenten, afsluiten
│       ├── network.rs          # QUIC-server, ontvangen/zenden per client, resampling, playout-timer, routering
│       ├── session.rs          # Clientsessies (multi-client, abonnementsverzamelingen)
│       ├── single_instance.rs  # Eén server per pc: een benoemde mutex, genomen voordat er een poort opengaat
│       ├── tracked_socket.rs   # UDP-socket met tellers per stroom + pariteitstests met de relay
│       ├── mdns.rs             # mDNS-dienstaankondiging (lokale ontdekking)
│       ├── tci.rs              # TciConnection: TCI-WebSocketclient + status + stromen
│       ├── tci_commands.rs     # TCI-commandozender (audio/IQ/_ex-commando's)
│       ├── tci_parser.rs       # TCI tekst-/binaire parser
│       ├── ctun_recenter.rs    # CTUN auto-hercentrering (auto_recenter_ex)
│       ├── audio_loops.rs      # Audiobundeling + IQ-consumerlussen
│       ├── spectrum.rs         # SpectrumProcessor: DDC-FFT-pijplijn + testgenerator
│       ├── vrx_manager.rs      # VRX-abonnementen/runtimes per client
│       ├── vrx_bridge.rs       # Brug tussen de IQ-stroom en de vrx-rs-engine
│       ├── ptt.rs              # PttController: PTT-veiligheid (bevat TciConnection)
│       ├── tx_recover.rs       # Zendaudio zoals de server hem ontvangt (Thetis en Yaesu)
│       ├── tx_intake.rs        # Wat een binnenkomend zendaudiopakket doet, per zender
│       ├── tx_replay.rs        # Herhaling van de zendketen
│       ├── tx_arrivals.rs      # Meting van binnenkomende zendpakketten
│       ├── tx_denial.rs        # Hoe vaak een client hoort dat zijn zendverzoek is geweigerd
│       ├── tx_orphan.rs        # Een zender die de server sleutelde en waarvan de eigenaar weg is
│       ├── pause_trim.rs       # De zendbuffer inhalen in de spraakpauzes
│       ├── trial.rs            # Proefopstelling van de zendketen (ontwikkeling)
│       ├── pa_policy.rs        # Wie mag versterken, en de drive als niemand dat doet
│       ├── cw_key_line.rs      # Sleutellijn van een Yaesu (RTS op de tweede USB-COM-poort)
│       ├── cw_playout.rs       # CW-weergave: sleutelflanken in, op tijd naar de radio
│       ├── test_serial.rs      # Nep-seriële poort voor de tests
│       ├── power_cap.rs        # RF-vermogensbegrenzing per positie (SPE/RF2K DriveDown)
│       ├── dxcluster.rs        # DX-Cluster telnetclient
│       ├── macros.rs           # CW-keyer-macro's
│       ├── yaesu/              # Yaesu FT-991A / FTX-1 CAT (in v2.7.0 uit yaesu.rs gesplitst)
│       │   ├── mod.rs          # YaesuController, YaesuState, commando-enum, slot-plumbing
│       │   ├── poll.rs         # Verbindingsruntime: poll-cadans, commandoafhandeling, watchdogs
│       │   ├── cat.rs          # Seriële helpers: CatPort-trait, cat_query-timeouts, buffer legen
│       │   ├── parse.rs        # CAT-antwoordparser (IF/SC/AC/RI/... -> YaesuState)
│       │   ├── memory.rs       # Geheugenkanalen + CTCSS/DCS lezen/schrijven, tonenwandeling, scanpauze
│       │   ├── ex_menu.rs      # FT-991A EX-menu lezen/schrijven
│       │   ├── audio.rs        # Yaesu USB-audiostromen (opname + TX-uitgang)
│       │   ├── tone_store.rs   # CTCSS/DCS per kanaal, bewaard naast de radio
│       │   ├── line_ptt.rs     # Zenden via een lijn van de USB-poort (RTS/DTR)
│       │   ├── tune_carrier.rs     # Het tunen van een Yaesu op zijn eigen draaggolf
│       │   └── tx_timing.rs    # Zendketen van een Yaesu, getimed zoals die van Thetis
│       ├── amplitec_b.rs       # Poort B van de Amplitec en de radio erop
│       ├── antenna_air.rs      # Geen antenne omgeschakeld terwijl de radiosoftware zendt
│       ├── buffer_view.rs      # Het live beeld van de zendbuffers
│       ├── exit_signal.rs      # Een stop van buiten het venster (SIGTERM, SIGINT, SIGHUP)
│       ├── iq_queue.rs         # De TCI-IQ-wachtrij naar de IQ-verwerker
│       ├── queue_report.rs     # Een begrensde wachtrij die iets verliest zegt dat
│       ├── serial_link.rs      # Eén serieel apparaat dat vanzelf terugkomt
│       ├── serial_ports.rs     # De seriële poorten onder namen die blijven
│       ├── tci_audio_rate.rs   # Hoe snel ontvangstaudio via TCI binnenkomt
│       ├── usb_identity.rs     # Welk USB-apparaat achter een COM-poort zit (Windows)
│       ├── yaesu_rx_gain.rs    # De ontvangstversterking van beide Yaesu-radio's
│       ├── amplitec.rs         # Amplitec antenneschakelaar
│       ├── rf2k.rs             # RF2K-S PA HTTP-controller
│       ├── spe_expert.rs       # SPE Expert 1.3K-FA seriële controller
│       ├── ultrabeam.rs        # UltraBeam RCU-06 seriële controller
│       ├── rotor.rs            # Rotorbesturing (EA7HG UDP-backend + dispatch)
│       ├── pstrotator.rs       # PstRotator UDP/XML rotorbackend (zenden)
│       ├── pstrotator_listen.rs # PstRotator/Log4OM inkomende luisteraar
│       ├── mcp2221_yaesu_rotor.rs # G-1000DXC-rotor via MCP2221A (ADC + zachte start)
│       ├── tuner.rs            # JC-4s/JC-3s tunercontrollers (MCP2221A USB-HID)
│       ├── mcp2221_debug.rs    # MCP2221A USB-HID-brug (GP2 + GP1 ADC)
│       ├── mcp2221_scan.rs     # USB-HID-bordscan + serieprogrammering
│       ├── audio_stats.rs      # Bandbreedte-/jitter-/verliesstatistiek per stroom
│       ├── config.rs           # Serverconfiguratie (persistent)
│       └── ui/                 # Server-GUI (egui), in v2.7.0 uit één bestand gesplitst
│           ├── mod.rs          # ServerApp-type + modulekoppeling
│           ├── app_state.rs    # ServerApp::new (constructie, config laden)
│           ├── startup.rs      # ServerApp::start_server (backends opstarten)
│           ├── update.rs       # eframe-updatelus + schermdispatch
│           ├── status_panel.rs # Status- en apparaatpanelen tijdens draaien
│           ├── arranger.rs     # Vensterschikker-matrix (apparaatvensters van de server)
│           ├── window_placement.rs # Monitorgeometrie
│           ├── utils.rs        # Gedeelde GUI-helpers (with_timeout, opmaak)
│           ├── chat_window.rs  # De chat in de server-GUI
│           ├── developer_mode.rs # De ontwikkelstand in de server-GUI
│           └── amplitec.rs / rf2k.rs / spe.rs / tuner.rs / ultrabeam.rs / rotor.rs / macros_ui.rs
├── sdr-remote-client/          # Desktopclient (egui)
│   ├── locales/                # rust-i18n UI-vertalingen (app.yml: EN/NL/DE/FR)
│   └── src/
│       ├── main.rs             # Opstarten, engine- + UI-threading, profielen, single-instance-guard
│       ├── audio.rs            # cpal AudioBackend-implementatie + apparatenlijst
│       ├── mdns.rs             # mDNS-serverontdekking (lokaal netwerk)
│       ├── midi.rs             # MIDI-controllerinvoer
│       ├── surface.rs          # Bedieningspanelen via USB HID (MasterHub, Streonor S6 Mini, N4 Pro)
│       ├── surface_render.rs   # De plaatjes op de schermen van een bedieningspaneel
│       ├── surface_look.rs     # Wanneer de USB-bus naar panelen wordt doorzocht
│       ├── websdr.rs           # Win32-venster + wry WebView (ingebedde WebSDR/KiwiSDR)
│       ├── catsync.rs          # WebSDR-kanaalcommunicatie, favorieten, ontdenderde freq-sync
│       ├── ble.rs              # Bluetooth-PTT-knop (YPC21 / PTT-Z01)
│       ├── paddle.rs           # Morsepaddle via MCP2221A
│       └── ui/                 # egui-UI (per gebied gesplitst; ui/mod.rs opgedeeld in v2.7.0)
│           ├── mod.rs          # SdrRemoteApp-state + gedeelde widgets (kanaalblokken, watervalring)
│           ├── app_state.rs    # App-constructie, config -> state, opstartcommando's
│           ├── update.rs       # Per-frame-update: panelen, tabdispatch, Radio-tabinhoud
│           ├── sync_state.rs   # RadioState -> UI-state (getypeerde spectrum-snapshots)
│           ├── persistence.rs  # Config opslaan/laden
│           ├── popouts.rs      # Gedeelde pop-outlevenscyclus (show_popout: geometrie, focus, sluiten)
│           ├── rx_controls.rs  # RX1/RX2-bedieningspanelen + RX2-spectrum
│           ├── vrx.rs          # VRX-kanalen: verzendhelpers, bediening, spectrumpaneel
│           ├── spectrum.rs     # Spectrum-/watervalplot + VRX-strookrenderer
│           ├── spectrum_content.rs # Gedeelde spectrumknoppenrijen (ref/zoom/FFT/hoogte)
│           ├── channel_spectrum.rs # Spectrum + s-meter + auto-ref per kanaal (getypeerde grens)
│           ├── tuning.rs       # Afstemhelpers
│           ├── controls/       # Herbruikbare bedieningswidgets met dekkingsinstrumentatie
│           │   ├── mod.rs / context.rs / state.rs / events.rs / coverage.rs
│           │   └── band.rs / mode.rs / frequency.rs
│           ├── meters.rs       # S-meter (balk + analoog)
│           ├── theme.rs        # Client-eigen themahelpers
│           ├── config.rs       # Configuratieopslag
│           ├── helpers.rs      # Gedeelde widgethelpers (sliders, hover)
│           ├── arranger.rs     # Vensterschikker-matrix (clientvensters, per monitor)
│           ├── window_placement.rs # Monitorgeometrie + pop-outplaatsing
│           ├── wizard.rs       # Verbindingswizard bij eerste start
│           ├── ble_screen.rs   # Instellingen en gebeurtenissen van de Bluetooth-PTT-knop
│           ├── paddle_screen.rs # Instellingen en gebeurtenissen van de morsepaddle
│           ├── developer_mode.rs # De ontwikkelstand op het serverscherm
│           ├── screens.rs      # Pakkettype-labels + resterende schermhelpers
│           ├── server_screen.rs / thetis_screen.rs / devices.rs / diversity_screen.rs / midi_screen.rs / radio_function.rs / radio_state.rs / surface_screen.rs
│           ├── surface_screen/ # De paneeltekening: window.rs, wizard.rs (carrousels), group_wizard.rs, look.rs
│           ├── audio_levels.rs     # De audioniveaus van de desktop
│           ├── buffer_view.rs      # De live buffers op het serverscherm
│           ├── panel_look_record.rs # Wat een paneel per functie toont, vastgelegd (toetsen)
│           ├── radio_function_record.rs # Wat elke radiofunctie doet, vastgelegd (toetsen)
│           ├── radio_state_record.rs # Wat elke radiofunctie toont, vastgelegd (toetsen)
│           ├── recording.rs        # Opnemen en afspelen, één weg voor elke knop
│           ├── surface_icons.rs    # De plaatjes van de panelen uit de map icons
│           ├── tx_spectrum.rs      # Het zendspectrum van een Yaesu
│           ├── yaesu_panel.rs  # Yaesu-bedieningsvenster (beide slots)
│           ├── yaesu_memory.rs # Yaesu-geheugenkanaaltabel
│           └── yaesu_menu.rs   # Yaesu EX-menu-editor (labels uit core/ftx1_ex_chart.rs)
└── sdr-remote-android/         # Android client (Kotlin/Compose + Rust via UniFFI)
    ├── src/
    │   ├── lib.rs              # JNI entrypoint, Android logging
    │   ├── bridge.rs           # UniFFI bridge (Rust ↔ Kotlin), AppState
    │   ├── audio_oboe.rs       # Oboe AudioBackend impl (AAudio)
    │   ├── logging.rs          # Een eigen logbestand op de telefoon
    │   ├── panels.rs           # De bedieningspanelen op de telefoon
    │   └── sdr_remote.udl      # UniFFI interface definitie
    └── android/                # Android Studio project
        └── app/src/main/java/com/sdrremote/
            ├── MainActivity.kt
            ├── SdrUiState.kt           # Compose UI-state-model
            ├── viewmodel/SdrViewModel.kt
            ├── ChatUiState.kt          # Chat-UI-state
            ├── service/                # AudioService, AudioRouting, BlePttController, MidiController
            ├── prefs/                  # Lokale voorkeuren (audio, Yaesu-zenden, ontwikkelstand)
            ├── nsd/                    # mDNS-serverontdekking
            ├── measure/                # NetworkMeter (meetstand)
            ├── panels/                 # De bedieningspanelen via USB OTG (PanelUsb)
            └── ui/
                ├── screens/            # MainScreen, ExternalDevicesScreen, ConnectWizard
                └── components/         # Compose UI componenten (RadioControls, StatsPanel, …)
```

> **Ook workspace-members:** `mcp2221-test` (een losstaande MCP2221A hardware-testharnas) en `yaesu-key-test` (een testprogramma om een Yaesu via een COM-poortlijn te sleutelen); geen van beide wordt meegeleverd. De map `vendor/mcp2221-hal` bevat een vendored dependency die de MCP2221A-paden gebruiken.

> **Internationalisatie (i18n).** Twee mechanismen naast elkaar: (1) een handgeschreven NL/EN-stringtabel in `sdr-remote-logic/src/i18n.rs` voor connect-status/foutmeldingen, gedeeld met Android via UniFFI; (2) sinds v2.5.0 een **rust-i18n**-systeem voor de desktop-UI-chrome (`sdr-remote-client/locales/app.yml`, EN-basis + NL/DE/FR) met een **taal-picker** in het Server-tabblad. Android heeft eigen string-resources (`values-nl/de/fr`) met OS-taal-detectie en EN-fallback. Ham-vaktermen, mode-namen en productnamen blijven onvertaald.

---

## 4. Dependencies

| Crate | Versie | Doel |
|-------|--------|------|
| `tokio` | 1 (full) | Async runtime (UDP, TCP, timers) |
| `audiopus` | 0.3.0-rc.0 | Opus codec bindings (8kHz narrowband, 16kHz wideband) |
| `cpal` | 0.15 | Audio I/O (WASAPI op Windows, desktop client) |
| `rubato` | 0.14 | Resampling (sinc interpolatie) |
| `ringbuf` | 0.4 | Lock-free SPSC ring buffer (audio thread ↔ netwerk thread) |
| `eframe`/`egui` | 0.29 | Desktop client UI |
| `log`/`env_logger` | 0.4/0.11 | Logging |
| `anyhow` | 1 | Foutafhandeling |
| `oboe` | 0.6 | Audio I/O (AAudio op Android) |
| `uniffi` | 0.28 | Rust ↔ Kotlin FFI bridge |
| `rustfft` | 6 | FFT voor spectrum verwerking (server; het zendspectrum in de desktopclient) |
| `tokio-tungstenite` | 0.24 | WebSocket: TCI naar Thetis (server) en wss naar de relay |
| `futures-util` | 0.3 | StreamExt/SinkExt voor WebSocket (server) |
| `serialport` | 4.7 | Serieel USB communicatie (apparaten) |
| `midir` | 0.10 | MIDI interface |
| `wry` | 0.54 | WebView voor embedded WebSDR/KiwiSDR venster (client, Windows) |
| `hmac`/`sha2` | 0.12/0.10 | HMAC-SHA256 authenticatie |
| `hkdf` | 0.12 | Sessiesleutel-afleiding (HKDF-SHA256, sinds v2.13) |
| `rand` | 0.8 | Random nonce generatie |
| `tracing`/`tracing-subscriber`/`tracing-appender` | 0.1/0.3/0.2 | Gestructureerde logging + roterende file-appender |
| `quinn` | 0.11 | QUIC: de versleutelde verbinding tussen app en server (sinds v2.13) |
| `rustls` | 0.23 | TLS 1.3 onder QUIC en voor wss naar de relay |
| `rcgen` | 0.13 | Zelfondertekend servercertificaat, bij elke start nieuw (sinds v2.13) |
| `bytes` | 1 | Pakketbuffers voor quinn |
| `socket2` | 0.5 | Socket-opties voor de UDP-poort van de server |
| `totp-lite`/`base32` | 2.0/0.5 | TOTP-tweestapsverificatie |
| `qrcode` | 0.14 | QR-code voor het instellen van TOTP (server-GUI) |
| `num_enum` | 0.7 | Protocolnummers naar enums |
| `mdns-sd` | 0.19.1 | mDNS: de server op het eigen netwerk vinden |
| `rust-i18n` | 3 | UI-vertalingen (desktop, server-GUI, chat) |
| `reqwest` | 0.12 | HTTP-client (RF2K-S, chat) |
| `serde`/`serde_json` | 1 | JSON (RF2K-S, chat, relay) |
| `chrono` | 0.4 | Tijd en datum in logs en chat |
| `mcp2221-hal` | 0.1 (vendored) | MCP2221A USB-HID (tuners, rotor, paddle) |
| `open` | 5 | Links openen in de browser (client) |
| `windows` | 0.58 | Win32/WinRT-API's (o.a. Bluetooth-PTT-knop, taal van het systeem) |
| `android_logger` | 0.14 | Logging naar logcat (Android) |
| `winresource` | 0.1 | Programma-icoon in de exe (build) |
| `hidapi` | 2.6 | USB HID voor de bedieningspanelen (desktop) |
| `image` | 0.25 | PNG en JPEG van de plaatjes op de panelen |
| `ab_glyph` | 0.2 | Tekst op de schermen van de panelen |
| `epaint_default_fonts` | 0.29 | Het lettertype Hack voor de schermen van de panelen in de app |

Alleen in de relay en de chatdienst op de VPS:

| Crate | Versie | Doel |
|-------|--------|------|
| `axum` | 0.7 | HTTP/WebSocket-server (relay) |
| `rusqlite` | 0.44 (bundled) | SQLite-opslag (stations, apparaten, postbus) |
| `argon2` | 0.5 | Wachtwoord-hash van de beheerder (relay) |
| `getrandom` | 0.2 | Sessiesleutels voor het beheer (chatdienst) |

**Build-optimalisatie:** Dependencies worden ook in dev mode geoptimaliseerd (`[profile.dev.package."*"] opt-level = 2`) omdat Opus en rubato te traag zijn zonder optimalisatie.

---

## 5. UDP Protocol

Binair handgeschreven protocol. Sinds v2.13 reist elk pakket binnen één QUIC-verbinding (UDP poort **4580**, of door de relay): als datagram, of over een korte eigen stream als het niet in één datagram past. Alle multi-byte waarden zijn big-endian. Maximum packet grootte: 33.000 bytes (voor spectrum data).

### Header (4 bytes)

Elk packet begint met dezelfde header:

| Offset | Grootte | Veld | Waarde |
|--------|---------|------|--------|
| 0 | 1 | Magic | `0xAA` |
| 1 | 1 | Version | `3` (opgehoogd 1→2 in v2.0.0, 2→3 in v2.0.3; client en server moeten dezelfde wire-VERSION delen; nodig maar sinds v2.13 niet voldoende: een client weigert ook een server die bij de handdruk geen bewijs geeft, zie sectie 27) |
| 2 | 1 | PacketType | Zie onder |
| 3 | 1 | Flags | Bit 0 = PTT actief; bit 1 = `AUDIO_WIDEBAND` (16 kHz Opus-payload); bit 2 = `HELD_BY_OTHER`; bit 3 = `SERVER_RELEASED`; bits 4-5 = over welke zender een `PttDenied` gaat; bits 6-7 vrij |

### Packet Types

#### Audio Packet (0x01): variabele lengte

Draagt gecodeerde Opus audio + PTT status. Wordt 50x per seconde verzonden (elke 20ms).

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x01, flags |
| 4-7 | 4 | Sequence | Oplopend volgnummer (u32, wrapping) |
| 8-11 | 4 | Timestamp | Milliseconden sinds start (u32) |
| 12-13 | 2 | OpusLen | Lengte opus data in bytes (u16) |
| 14+ | N | OpusData | Opus-gecodeerde audio |

**Totaal:** 14 + N bytes (typisch ~40-60 bytes bij 12.8 kbps narrowband, ~60-80 bytes bij wideband)

PTT-only packets (zonder audio) hebben OpusLen=0 en worden gebruikt voor PTT burst bij state change.

#### AudioRx2 (0x0E)

RX2 audio van de tweede ontvanger. Zelfde binair formaat als Audio.

#### AudioYaesu (0x16)

Yaesu FT-991A audio stream. Zelfde binair formaat als Audio.

#### Heartbeat (0x02): 16-52 bytes

Periodiek (elke 500ms) door client verzonden voor verbindingsbewaking en RTT-meting.

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x02, flags |
| 4-7 | 4 | Sequence | Heartbeat volgnummer (u32) |
| 8-11 | 4 | LocalTime | Client timestamp in ms (u32) |
| 12-13 | 2 | RTT | Laatst gemeten RTT in ms (u16) |
| 14 | 1 | LossPercent | Geschat packet loss % (u8) |
| 15 | 1 | JitterMs | Geschatte jitter in ms (u8) |
| 16-19 | 4 | Capabilities | Client capability flags (u32, optioneel) |
| 20-51 | 32 | VersionTag | Versie en build van de afzender (optioneel; sinds v2.13) |

Backward compatible: oude clients zonder capabilities (16 bytes) worden geaccepteerd.

#### HeartbeatAck (0x03): 12-54 bytes

Server antwoord op Heartbeat. Echoot de client's timestamp terug voor RTT-berekening.

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x03, flags |
| 4-7 | 4 | EchoSequence | Geechode heartbeat sequence |
| 8-11 | 4 | EchoTime | Geechode client timestamp |
| 12-15 | 4 | Capabilities | De capabilities van de server (u32, optioneel) |
| 16-19 | 4 | StateFlags | `ServerStateFlags`-bitveld (u32, optioneel; geadverteerd via capability-bit 3) |
| 20-21 | 2 | SubscriptionMask | De abonnementen die de server voor deze client houdt (optioneel; sinds v2.13) |
| 22-53 | 32 | VersionTag | Versie en build van de server (optioneel; sinds v2.13) |

Backward-compatible: een oudere server stuurt alleen 12-16 bytes (geen StateFlags); een client die een ontbrekend veld leest behandelt het als nul. (Een server van vóór v2.13 komt de handdruk niet meer door, sectie 27; dit beschrijft nog hoe een korte ack gelezen wordt.)

**Capability flags:**

| Bit | Naam | Beschrijving |
|-----|------|--------------|
| 0 | WIDEBAND_AUDIO | 16kHz wideband Opus (door geen huidige build gezet of gelezen) |
| 1 | SPECTRUM | Spectrum/waterfall data (door geen huidige build gezet of gelezen) |
| 2 | RX2 | RX2/VFO-B dual receiver (door geen huidige build gezet of gelezen) |
| 3 | REPORTS_STATE_FLAGS | Server vult het HeartbeatAck StateFlags-veld (bv. `SINGLE_RECEIVER`) |
| 4 | FINE_SPECTRUM_VIEW | Server kent `SpectrumPanFine`, `Rx2SpectrumPanFine`, `VrxSpectrumSpanFine` en `VrxSpectrumSpanFine2`; de client stuurt ze alleen dan (2.13.1) |
| 5 | SIGNED_AGC_GAIN | Server leest `AgcGain` en `Rx2AgcGain` als getekende dB (i16); de client stuurt een gain onder 0 dB alleen dan, een oudere server zou -10 als 120 lezen (2.14.2) |
| 6 | BUFFER_VIEW | Van de server: hij stuurt de live buffers (`BufferView`). Van de client, in zijn hartslag: hij wil ze nu; de server stuurt alleen naar een client zolang zijn laatste hartslag van de afgelopen 2 s dat zei (2.14.2) |
| 7 | RX_BUFFER_VIEW | Alleen van de client, in zijn hartslag, naast bit 6: hij wil ook de ontvangstbuffer (`RxBufferView`). De server stuurt die alleen naar een client zolang zijn laatste hartslag van de afgelopen 2 s dat zei; een client die alleen bit 6 zet, krijgt geen `RxBufferView` (2.14.2) |

De server zet bit 3 tot en met 6, wat de client ook stuurt; bit 7 zet hij niet, dat komt alleen van de client. Een client zet bit 6 en 7 samen zolang hij de buffers tekent. Bit 0-2 worden door geen huidige build gezet of gelezen. De client leest elk bit los, en een bit dat hij niet kent negeert hij.

#### Control Packet (0x04): 7 bytes

Stuurt bedieningscommando's (bidirectioneel).

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x04, flags |
| 4 | 1 | ControlId | Type besturing (zie onder) |
| 5-6 | 2 | Value | Waarde (u16) |
| 7-10 | 4 | Seq | Volgnummer (u32), alleen client -> server (sinds v2.13, optioneel) |

**Bevestigde bediening (sinds v2.13).** Een client van v2.13 zet er een volgnummer achter; het
pakket is dan 11 bytes (`YaesuControl` 0x2C: 12). Een server van v2.13 beantwoordt elke
genummerde bediening met `ControlAck` (0x37, header + het volgnummer, u32) en past hem alleen toe
als het nummer nieuwer is dan het laatst toegepaste voor dezelfde bediening: een late kopie van
"PTT aan" die na "uit" binnenkomt, wordt niet toegepast. Een handeling (een VFO-wissel, de
V/M-knop, een rauwe Yaesu-knop, een clarifier-stap, het lezen of schrijven van geheugens of menu's,
een diversity-auto-null) kent geen volgorde: elk nummer wordt één keer uitgevoerd, in welke volgorde het ook aankomt. De client
herhaalt een bediening die de server niet bevestigt (eerst na 1,5 rondreis, tussen 100 en 500 ms,
daarna telkens het dubbele; hooguit vier herhalingen, dus opgeven na 1,5 tot 7,5 s), en alleen zodra de server van deze sessie minstens één bediening heeft
bevestigd. Een oudere server leest de eerste 7 (8) bytes en bevestigt nooit, dus naar hem gaat
niets herhaald; een oudere client stuurt geen nummer en wordt bediend als voorheen.

**ControlId waarden (Thetis RX1):**

| ID | Naam | Waarden | TCI commando |
|----|------|---------|--------------|
| 0x01 | Rx1AfGain | 0-100 | `volume` / `rx_volume:0,0,dB` |
| 0x02 | PowerOnOff | 0/1 | `start;` / `stop;` |
| 0x03 | TxProfile | 0-99 | `tx_profile_ex` push + set |
| 0x04 | NoiseReduction | 0-4 (0=uit, 1=NR1..4=NR4) | `rx_nr_enable_ex:0,enabled,level` |
| 0x05 | AutoNotchFilter | 0/1 | `rx_anf_enable:0,bool` |
| 0x06 | DriveLevel | 0-100 | `drive:0,level` |
| 0x0D | ThetisStarting | 0/1 | `start;` / `stop;` |
| 0x1E | MonitorOn | 0/1 | `mon_enable:bool` |
| 0x1F | ThetisTune | 0/1 | `tune:0,bool` |

**ControlId waarden (Spectrum):**

| ID | Naam | Waarden | Beschrijving |
|----|------|---------|-------------|
| 0x07 | SpectrumEnable | 0/1 | Spectrum aan/uit per client |
| 0x08 | SpectrumFps | 5-30 | Frame rate |
| 0x09 | SpectrumZoom | 10-10240 | Zoom niveau (waarde/10 = factor, bijv. 320=32x) |
| 0x0A | SpectrumPan | 0-10000 | Pan positie ((pan+0.5)x10000, 5000=center) |
| 0x0B | FilterLow | signed Hz | Filter low cut (i16 als u16) |
| 0x0C | FilterHigh | signed Hz | Filter high cut (i16 als u16) |
| 0x1A | SpectrumMaxBins | 64-32768 | Max bins per packet (0=default 8192) |
| 0x1C | SpectrumFftSize | 0, 32-512 | FFT-grootte in K (0 = auto); de server draait de eerstvolgende macht van twee, hooguit `MAX_FFT_SIZE_K` (512K). Per ontvanger, voor elke client |
| 0x1D | SpectrumBinDepth | 8/16 | Bin depth: 8=u8 (1 byte/bin), 16=u16 (2 bytes/bin) |

**ControlId waarden (RX2/VFO-B):**

| ID | Naam | Waarden | Beschrijving |
|----|------|---------|-------------|
| 0x0E | Rx2Enable | 0/1 | RX2 aan/uit |
| 0x0F | Rx2AfGain | 0-100 | RX2 AF volume: TCI `rx_volume:1,0,dB` |
| 0x10 | Rx2SpectrumZoom | 10-10240 | Zoom |
| 0x11 | Rx2SpectrumPan | 0-10000 | Pan |
| 0x12 | Rx2FilterLow | signed Hz | RX2 filter low |
| 0x13 | Rx2FilterHigh | signed Hz | RX2 filter high |
| 0x14 | VfoSync | 0/1 | VFO-B volgt VFO-A |
| 0x15 | Rx2SpectrumEnable | 0/1 | RX2 spectrum |
| 0x16 | Rx2SpectrumFps | 5-30 | RX2 spectrum FPS |
| 0x17 | Rx2NoiseReduction | 0-4 | RX2 NR level |
| 0x18 | Rx2AutoNotchFilter | 0/1 | RX2 ANF |
| 0x19 | VfoSwap | trigger | VFO A<->B swap: TCI `vfo_swap_ex` |
| 0x1B | Rx2SpectrumMaxBins | 64-32768 | RX2 max bins |
| 0x3D | DdcSampleRateRx1 | kHz (bijv. 384) | Per-RX DDC rate (stock `iq_samplerate`, fork `ddc_sample_rate_ex`) |
| 0x3E | DdcSampleRateRx2 | kHz | Per-RX DDC rate RX2 |
| 0x9C | DdcCentreRx1 | kHz, afgerond (0 = onbekend) | Server → client: het DDC-midden van RX1 dat de VRX op de server gebruikt; ook zonder volle-bandspectrum (build 231) |
| 0x9D | DdcCentreRx2 | kHz | Idem voor RX2 |
| 0x9E | SpectrumPanFine | 0-65534 (32767 = midden) | RX1-pan in stappen van 1/65534 van de ontvanger (6 Hz bij 384 kHz). Gaat naast `SpectrumPan`; zodra hij binnenkomt negeert de server de grove van die sessie (2.13.1) |
| 0x9F | Rx2SpectrumPanFine | 0-65534 | Idem voor RX2; de vlag die de grove pan negeert is er één voor beide ontvangers |
| 0x3F | Rx2SpectrumFftSize | 0, 32-512 | Idem voor RX2 |

**ControlId waarden, TCI Controls (v0.5.3):**

| ID | Naam | Waarden | TCI commando |
|----|------|---------|-------------|
| 0x30 | AgcMode | 0-5 (off/long/slow/med/fast/custom) | `agc_mode` |
| 0x31 | AgcGain | -20..120 dB (i16 als u16) | `agc_gain` |
| 0x32 | RitEnable | 0/1 | `rit_enable` |
| 0x33 | RitOffset | i16 als u16 (Hz) | `rit_offset` |
| 0x34 | XitEnable | 0/1 | `xit_enable` |
| 0x35 | XitOffset | i16 als u16 (Hz) | `xit_offset` |
| 0x36 | SqlEnable | 0/1 | `sql_enable` |
| 0x37 | SqlLevel | 0-140 (-140..0 dB op TCI) | `sql_level` |
| 0x38 | NoiseBlanker | 0/1 | `rx_nb_enable` |
| 0x39 | CwKeyerSpeed | 1-60 WPM | `cw_keyer_speed` |
| 0x3A | VfoLock | 0/1 | `vfo_lock` |
| 0x3B | Binaural | 0/1 | `rx_bin_enable` |
| 0x3C | ApfEnable | 0/1 | `rx_apf_enable` |

**ControlId waarden (Diversity):**

| ID | Naam | Waarden | Beschrijving |
|----|------|---------|-------------|
| 0x40 | DiversityEnable | 0/1 | Diversity aan/uit |
| 0x41 | DiversityRef | 0=RX2, 1=RX1 | Referentiebron |
| 0x42 | DiversitySource | 0=RX1+RX2, 1=RX1, 2=RX2 | RX bron |
| 0x43 | DiversityGainRx1 | gain x1000 | Bijv. 2500 = 2.500 |
| 0x44 | DiversityGainRx2 | gain x1000 | Bijv. 2500 = 2.500 |
| 0x45 | DiversityPhase | phase x100 + 18000 | 18000=0deg, 0=-180deg, 36000=+180deg |
| 0x46 | DiversityRead | trigger | Lees diversity state uit Thetis |
| 0x47 | DiversityGainMulti | 100-1000 (×100, = 1.00..10.00) | Diversity gain multiplier (`diversity_gain_multi_ex`, alleen fork) |
| 0x48 | AgcAutoRx1 | 0/1 | AGC auto mode RX1 |
| 0x49 | AgcAutoRx2 | 0/1 | AGC auto mode RX2 |
| 0x4A | DiversityAutoNull | 1=start | Start Smart auto-null (Thetis-side) |

**ControlId waarden (RX2 TCI Controls):**

| ID | Naam | Waarden | TCI commando |
|----|------|---------|-------------|
| 0x50 | Rx2AgcMode | 0-5 | `agc_mode` rx=1 |
| 0x51 | Rx2AgcGain | -20..120 dB (i16 als u16) | `agc_gain` rx=1 |
| 0x52 | Rx2SqlEnable | 0/1 | `sql_enable` rx=1 |
| 0x53 | Rx2SqlLevel | 0-140 (-140..0 dB op TCI) | `sql_level` rx=1 |
| 0x54 | Rx2NoiseBlanker | 0/1 | `rx_nb_enable` rx=1 |
| 0x55 | Rx2Binaural | 0/1 | `rx_bin_enable` rx=1 |
| 0x56 | Rx2ApfEnable | 0/1 | `rx_apf_enable` rx=1 |
| 0x57 | Rx2VfoLock | 0/1 | `vfo_lock` rx=1 |

**ControlId waarden, Extra Controls (v0.6.x):**

| ID | Naam | Waarden | Beschrijving |
|----|------|---------|-------------|
| 0x58 | TuneDrive | 0-100 | Tune drive level |
| 0x59 | MonitorVolume | dB (i8 als u16, typ. -40..0) | Monitor volume |
| 0x5A | Mute | 0/1 | Master mute |
| 0x5B | RxMute | 0/1 | RX mute |
| 0x5C | ManualNotchFilter | 0/1 | Handmatige notch filter RX1 |
| 0x5D | RxBalance | -40..+40 (i8 als u16) | RX audio balans |
| 0x5E | CwKey | 0/1 | CW key down/up |
| 0x5F | CwMacroStop | trigger | Stop CW macro |
| 0x60 | Rx2ManualNotchFilter | 0/1 | Handmatige notch filter RX2 |
| 0x61 | ThetisSwr | SWR x100 | SWR broadcast tijdens TX (bijv. 150 = 1.50:1) |
| 0x62 | AudioMode | 0-2 | Audio routing (0=Mono, 1=Binaural, 2=Split) |
| 0x63 | AllowZoomBelow2x | 0/1 | Per-client setup-vink voor sub-2× zoom (smear trade-off; gebruikt door `auto_recenter_ex`) |

**ControlId waarden (Yaesu):**

| ID | Naam | Waarden | Beschrijving |
|----|------|---------|-------------|
| 0x20 | YaesuEnable | 0/1 | Yaesu audio+state stream |
| 0x21 | YaesuPtt | 0/1 | Gereserveerd: een server negeert hem; de PTT van een Yaesu is de vlag op zijn `AudioYaesu`-pakketten |
| 0x22 | YaesuFreq | - | Gebruikt FrequencyPacket formaat |
| 0x23 | YaesuMicGain | gain x100 | Verouderd: een Yaesu-micgain op de server (200 = 2,0x); een huidige client stuurt hem niet |
| 0x24 | YaesuMode | mode nr | Operating mode |
| 0x25 | YaesuReadMemories | 0 = lees de radio nu, 1 = de serverkopie volstaat | Lees alle geheugens |
| 0x26 | YaesuRecallMemory | 1-117 | Memory channel recall (991A 1-117 incl. PMS; FTX-1 5-cijferig) |
| 0x27 | YaesuWriteMemories | trigger | Schrijf alle geheugens |
| 0x28 | YaesuSelectVfo | 0=A, 1=B, 2=swap, 3=V/M (wissel VFO/geheugen) | VFO selectie |
| 0x29 | YaesuSquelch | 0-255 | Squelch niveau |
| 0x2A | YaesuRfGain | 0-255 | RF gain |
| 0x2B | YaesuRadioMicGain | 0-100 | Radio mic gain (niet ThetisLink TX gain) |
| 0x2C | YaesuRfPower | 0-100 | RF vermogen |
| 0x2D | YaesuButton | button ID | Raw CAT button |
| 0x2E | YaesuReadMenus | 0 = lees de radio nu, 1 = de serverkopie volstaat | Lees alle 153 EX menu items |
| 0x2F | YaesuSetMenu | menu nr | Stel EX menu in |

Control packets zijn **bidirectioneel**: client->server stuurt wijzigingen, server->client broadcast de huidige staat.

#### Disconnect Packet (0x05): 4 bytes

Nette afmelding. Alleen de header, geen payload.

#### PttDenied Packet (0x06): 4 bytes

Server -> client, alleen een header: één weigering, over één zender. Zowel de
reden als de zender zitten in de vlaggenbyte.

- **Bit 3, `SERVER_RELEASED`: waarom.** Uit: een andere client bezit deze
  zender. Aan: de server heeft hem zelf losgelaten, omdat de radio stopte of
  omdat zijn TX-time-out bijna afliep. De client moet die twee uit elkaar
  houden. In het eerste geval mag een vastgehouden knop blijven vragen, want
  hij komt aan de beurt; in het tweede moet hij eerst worden losgelaten, anders
  loopt hij regelrecht dezelfde time-out weer in.
- **Bits 4-5: welke zender.** 0 = niet gezegd, 1 = Thetis, 2 = radio 1,
  3 = radio 2. Een server van voor deze uitbreiding stuurt nullen; de client
  valt dan terug op de aanname dat de weigering gaat over alles waar hij op dat
  moment om vraagt, zoals hij ook vóór deze uitbreiding deed. Die terugval klopt precies met
  één zender in de lucht en is te breed met meer, en dat is waar deze bits voor
  zijn.

Het pakket blijft vier bytes en de protocolversie verandert niet, dus een peer
aan welke kant dan ook die deze bits niet kent merkt er niets van: onbekende
vlaggenbits worden genegeerd en de versiebyte wordt exact vergeleken.

Thetis-weigeringen worden afgeknepen tot één per seconde per client zolang het
verzoek blijft binnenkomen. Thetis-PTT rijdt mee op de audiopakketten, dus elke
geweigerde beantwoorden is er vijftig per seconde.

#### Frequency Packet (0x07): 12 bytes

Bidirectioneel: server->client (readback) en client->server (set).

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x07, flags |
| 4-11 | 8 | FrequencyHz | VFO-A frequentie in Hz (u64) |

#### FrequencyRx2 (0x0F): 12 bytes

Zelfde formaat als Frequency, voor VFO-B.

#### FrequencyYaesu (0x18): 12 bytes

Zelfde formaat, voor Yaesu frequentie instelling.

#### Mode Packet (0x08): 5 bytes

Bidirectioneel. Mode waarden: 00=LSB, 01=USB, 05=FM, 06=AM (Thetis ZZMD waarden).

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x08, flags |
| 4 | 1 | Mode | Operating mode (u8) |

#### ModeRx2 (0x10): 5 bytes

Zelfde formaat, voor RX2 mode.

#### S-meter Packet (0x09): 6 bytes

Server->client. Sinds wire-VERSION 3 is het `Level`-veld een **signed i16 in deci-eenheden**: op RX is het dBm×10 (bv. -73 dBm → S9 → waarde -730); tijdens TX is het forward power in watts×10. De client mapt dBm naar de 0-228 S-meter-displayschaal (S0=0, S9=108, S9+60=228). (Vóór VERSION 3 was dit een unsigned 0-260 displaywaarde.)

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x09, flags |
| 4-5 | 2 | Level | S-meter niveau (dBm×10) of TX power (W×10): **signed i16** |

Sinds v2.14.2 zet de server in de vlaggenbyte van de header `RADIO_ON_AIR` (0x80) zolang de radio uitzendt, ook bij een over op de radiosoftware zelf of een TUNE; de client telt de ontvangstaudio die dan ontbreekt niet als verlies. Het geldt voor elk soort S-meterpakket. Een oudere client negeert de bit.

#### SmeterRx2 (0x11): 6 bytes

Zelfde formaat, RX2 S-meter.

#### Spectrum Packet (0x0A): 18 + N bytes

Server->client. Spectrum data gecentreerd op VFO frequentie (DDC I/Q modus). Aantal bins is dynamisch per client (afhankelijk van schermresolutie x zoom).

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x0A, flags |
| 4-5 | 2 | Sequence | Frame volgnummer (u16, wrapping) |
| 6-7 | 2 | NumBins | Aantal spectrum bins (u16, 512-32768) |
| 8-11 | 4 | CenterFreqHz | Centrum frequentie in Hz (u32) |
| 12-15 | 4 | SpanHz | Span in Hz (u32, = DDC sample rate) |
| 16 | 1 | RefLevel | Referentieniveau dBm (i8) |
| 17 | 1 | DbPerUnit | Bin depth: 1=u8 (1 byte/bin), 2=u16 (2 bytes/bin) |
| 18+ | NxB | Bins | Log power waarden (u8: 0-255 of u16: 0-65535, maps -150...-30 dB) |

**Dynamic bins:** Desktop client berekent automatisch `screen_width x zoom` (range 512-32768). Server extraheert per client het juiste aantal bins uit de FFT smoothed buffer.

#### FullSpectrum (0x0B) / FullSpectrumRx2 (0x13)

Volledige DDC spectrum row voor waterfall history. Zelfde formaat als Spectrum.

#### SpectrumRx2 (0x12)

RX2 spectrum data. Zelfde formaat als Spectrum.

#### EquipmentStatus (0x0C): variabele lengte

Server -> client, elke 200ms. Status van extern apparaat.

| Veld | Type | Beschrijving |
|------|------|-------------|
| device_type | u8 | DeviceType enum |
| switch_a | u8 | Apparaat-specifiek |
| switch_b | u8 | Apparaat-specifiek |
| connected | bool | Hardware online |
| labels | Option\<String\> | Komma-gescheiden extra data |

#### EquipmentCommand (0x0D): variabele lengte

Client -> server. Commando naar extern apparaat.

| Veld | Type | Beschrijving |
|------|------|-------------|
| device_type | u8 | Doelapparaat |
| command_id | u8 | Commando (apparaat-specifiek) |
| data | Vec\<u8\> | Parameters (variabele lengte) |

#### Spot (0x14): variabele lengte

DX cluster spot (server -> client).

#### TxProfiles (0x15): variabele lengte

TX profiel lijst met namen (server -> client).

#### YaesuState (0x17): variabele lengte

Yaesu radio state (server -> client).

#### YaesuMemoryData (0x19): variabele lengte

Yaesu memory data (server -> client, tab-separated text).

#### AudioBinR (0x1A): [deprecated]

Binaural right channel audio. Vervangen door AudioMultiCh (0x1B).

#### AudioMultiCh (0x1B): variabele lengte

Multi-channel audio: bundelt 1-4 mono Opus frames in een enkel UDP packet. Perfecte sync: alle kanalen delen een sequence number en timestamp.

| Offset | Grootte | Veld | Beschrijving |
|--------|---------|------|--------------|
| 0-3 | 4 | Header | Magic, version, type=0x1B, flags |
| 4-7 | 4 | Sequence | Oplopend volgnummer (u32, wrapping) |
| 8-11 | 4 | Timestamp | Milliseconden sinds start (u32) |
| 12 | 1 | ChannelCount | Aantal kanalen (1-4) |
| 13+ | variabel | Channels | Per kanaal: channel_id(1) + opus_len(2) + opus_data(N) |

**Channel IDs:**

| ID | Kanaal | Beschrijving |
|----|--------|-------------|
| 0 | RX1 | RX1 mono (of RX1-L bij binaural) |
| 1 | BinR | RX1-R binaural right (alleen aanwezig bij BIN aan) |
| 2 | RX2 | RX2 mono |
| 3 | Yaesu | Gereserveerd voor toekomstige bundeling |

**Per-client filtering:** Server stuurt alle kanalen, client filtert op basis van platform en audio routing mode. Android ontvangt standaard alleen CH0 (RX1).

#### Authentication Packets

| Type ID | Naam | Richting | Payload |
|---------|------|----------|---------|
| 0x30 | AuthChallenge | Server -> Client | 16-byte nonce |
| 0x31 | AuthResponse | Client -> Server | 32-byte HMAC, plus de 16-byte nonce van de client (sinds v2.13) |
| 0x32 | AuthResult | Server -> Client | 1 byte: 0=rejected, 1=accepted, 2=totp_required, plus een 32-byte serverbewijs (sinds v2.13) |
| 0x33 | TotpChallenge | Server -> Client | (geen payload, signaleert TOTP invoer) |
| 0x34 | TotpResponse | Client -> Server | 2-byte length + UTF-8 TOTP code (6 cijfers) |
| 0x37 | ControlAck | Server -> Client | 4-byte volgnummer van een genummerde bediening (sinds v2.13; zie Control Packet) |
| 0x38 | PunchOffer | Client -> Server | het openbare adres van de client: familie (4 of 6), adres, poort u16 (sinds v2.13; alleen binnen QUIC, voor een directe verbinding door gaten prikken) |
| 0x39 | PunchReady | Server -> Client | het adres waarvandaan de server prikte, zelfde opbouw (sinds v2.13; alleen binnen QUIC) |
| 0x3A | PunchLocal | Server -> Client | de eigen poort van de server op zijn lokale adres, achter dezelfde router, zelfde opbouw; het antwoord op een aanbod in plaats van een prik (sinds v2.13; alleen binnen QUIC) |
| 0x3B | BufferView | Server -> Client | tien keer per seconde naar een client die erom vraagt (capability-bit 6), per zendketen zolang die afspeelt (tussen de overs niets): de zendketen (0 de radiosoftware, Thetis of hpsdr-rs; 1 radio 1; 2 radio 2), het hoogste doel en de hoogste diepte van de jitterbuffer van de server in frames van 20 ms, de hoogste voorsprong van de ring naar de radio in ms (0xFFFF: geen), en doorlopende tellers (in een pauze, door de terugval, weggegooid boven de grens); 21 bytes (sinds 2.14.2) |
| 0x3C | RxBufferView | Server -> Client | de ontvangstbuffer van de server voor dezelfde weergave, waar het geluid wacht tot een frame van 20 ms vol is; tien keer per seconde naar een client die erom vraagt (capability-bit 7), ook als niemand zendt: de bron (0 de radiosoftware, Thetis of hpsdr-rs; 1 radio 1; 2 radio 2) en de hoogste vulling van het interval in ms (u16, big-endian). Een bron zonder meting in het interval stuurt niets; vandaag meet alleen de ontvangst van de radiosoftware (bron 0). 7 bytes (sinds 2.14.2) |

### Protocol-uitbreidingen (v2.2.0)

Wire-protocol `VERSION` blijft **3** in v2.2.0: de VRX- en tweede-radio-features zijn **puur additief**. De nieuwe packet-types gebruiken het tot dusver vrije gat `0x21`–`0x29` en worden (de echte back-compat-garantie) alleen verstuurd naar clients die expliciet abonneren (per-client gating, zie hieronder), dus een v2.1.x-peer ontvangt ze überhaupt niet. Geen enkele bestaande packet-layout is gewijzigd, dus een v2.1.x-client en een v2.2.0-server werken volledig samen.

#### Nieuwe packet-types

| ID | Naam | Richting | Layout / opmerkingen |
|----|------|----------|----------------------|
| 0x21 | AudioVrx | Server -> Client | VRX-audio. `header(4) + sequence(4) + timestamp(4) + vrx_id(1) + opus_len(2) + opus_data(N)` = 15 + N bytes. `vrx_id` multiplext VRX1/VRX2 op dezelfde socket. Narrowband (8 kHz) of wideband (16 kHz) via de header-`AUDIO_WIDEBAND`-flag. |
| 0x22 | FrequencyVrx | Client -> Server | VRX absolute luisterfrequentie. `header(4) + vrx_id(1) + frequency_hz(8)` = 13 bytes. De server berekent de bin-offset t.o.v. het huidige DDC-centrum. |
| 0x23 | SpectrumVrx1 | Server -> Client | VRX1 high-resolution geëxtraheerde spectrum-view. Zelfde layout als `Spectrum` (0x0A). |
| 0x24 | SpectrumVrx2 | Server -> Client | VRX2 high-resolution geëxtraheerde spectrum-view. Zelfde layout als `Spectrum`. |
| 0x25 | AudioYaesu2 | Server -> Client | Slot-1 (tweede radio) audio. Byte-identieke layout aan `AudioYaesu` (0x16). |
| 0x26 | YaesuState2 | Server -> Client | Slot-1 radio-state. Byte-identieke layout aan `YaesuState` (0x17). |
| 0x27 | FrequencyYaesu2 | Client -> Server | Slot-1 frequentie-set. Byte-identieke layout aan `FrequencyYaesu` (0x18). |
| 0x28 | YaesuMemoryData2 | Server -> Client | Slot-1 memory-data (tab-gescheiden tekst). Zelfde layout als `YaesuMemoryData` (0x19). |
| 0x29 | RadioInfo | Server -> Client | Per-radio model-info: `slot(1) + model(1)` (model 0 = FT-991A, 1 = FTX-1). Laat een dual-radio-bewuste client de panelen correct labelen. Apart packet zodat de byte-identieke slot-0 `YaesuState` ongemoeid blijft. |

#### Nieuwe ControlId-waarden

De tweede-radio-controls zijn een 1:1 spiegel van de slot-0 Yaesu-controls (`0x20`–`0x2F`) op het vrije bereik `0x80`–`0x8F`; de VRX-controls staan op `0x67`–`0x74`. Drie eerder gereserveerde IDs zijn nu ook in gebruik.

| ID | Naam | Waarden | Beschrijving |
|----|------|---------|--------------|
| 0x66 | ThetisWidebandAudio | 0/1 | RX-audio-bandbreedte: 0 = narrowband 8 kHz (default), 1 = wideband 16 kHz. Geen capability-bit bepaalt het: een server die hem niet kent blijft narrowband. |
| 0x67 | VrxEnable | 0/1 | VRX1 enable + **audio-subscription-gate**. Bij 1 draait de server de channelizer op RX1-IQ en streamt VRX-audio. |
| 0x68 | VrxMode | 0=USB, 1=LSB, 2=AM, 3=SAM, 4=FM | VRX1 demod-mode |
| 0x69 | VrxVolume | volume x100 (0..200) | VRX1 mix-volume (client-side toegepast) |
| 0x6A | VrxEnable2 | 0/1 | VRX2 enable + audio-subscription-gate (RX2-IQ + VFO-B) |
| 0x6B | VrxMode2 | 0=USB, 1=LSB, 2=AM, 3=SAM, 4=FM | VRX2 demod-mode |
| 0x6C | VrxVolume2 | volume x100 | VRX2 mix-gain (client-side) |
| 0x6D | VrxFilterLow | signed Hz (i16 als u16) | VRX1 SSB-filter laagrand |
| 0x6E | VrxFilterHigh | signed Hz | VRX1 SSB-filter hoogrand |
| 0x6F | VrxFilterLow2 | signed Hz | VRX2 SSB-filter laagrand |
| 0x70 | VrxFilterHigh2 | signed Hz | VRX2 SSB-filter hoogrand |
| 0x71 | VrxSpectrumEnable | 0/1 | VRX1 high-res spectrum-extractie + spectrum-subscription-gate |
| 0x72 | VrxSpectrumEnable2 | 0/1 | VRX2 high-res spectrum-extractie-gate |
| 0x73 | VrxSpectrumSpanKhz | kHz (u16) | VRX1 high-res spectrum-vensterbreedte |
| 0x74 | VrxSpectrumSpanKhz2 | kHz (u16) | VRX2 high-res spectrum-vensterbreedte |
| 0xA0 | VrxSpectrumSpanFine | stappen van 25 Hz (u16) | VRX1-vensterbreedte, naast `VrxSpectrumSpanKhz`: in hele kHz stopte de VRX met inzoomen bij de DDC-rate / 1000 (2.13.1) |
| 0xA1 | VrxSpectrumSpanFine2 | stappen van 25 Hz (u16) | Idem voor VRX2 |
| 0xA2 | Rx2StateEnable | 0/1 | Abonnement op de toestand van RX2 (frequentie, mode, S-meter, bediening) zonder zijn audio of spectrum, zoals `YaesuStateEnable`; standaard uit. Een oudere server negeert hem (2.15.0) |
| 0xA3 | TunePower | tienden van een watt | Server → client: het voorwaartse vermogen terwijl de radiosoftware tunet, los van het S-meterpakket. Alleen naar een client met capability-bit 8 (`TUNE_POWER`) (2.15.0) |
| 0x80 | Yaesu2Enable | 0/1 | Slot-1 stream-enable + **slot-1 subscription-gate**. Spiegel van `YaesuEnable` (0x20). |
| 0x81..0x8F | Yaesu2Ptt … Yaesu2SetMenu | (per slot-0 spiegel) | 1:1 spiegel van de slot-0 Yaesu-controls `0x21`–`0x2F` (PTT, freq, mic-gain, mode, memory read/recall/write, VFO-select, squelch, RF-gain, radio-mic-gain, RF-power, raw button, read/set EX-menu). |

#### Per-client subscription-gating

De nieuwe packet-types worden **nooit naar elke client gebroadcast**: elk gaat alleen naar clients die expliciet hebben opt-in gegeven, via hetzelfde mechanisme dat de tweede radio gate't:

- **VRX-audio** (`AudioVrx`): een client ontvangt het pas nadat ze `VrxEnable` (VRX1) of `VrxEnable2` (VRX2) met waarde 1 heeft gestuurd. Server-side filtert `SessionManager::vrx_audio_addrs(ch)` de broadcast-lijst tot alleen geabonneerde, geauthenticeerde clients.
- **VRX high-res spectrum** (`SpectrumVrx1/2`): gegate door `VrxSpectrumEnable` / `VrxSpectrumEnable2` via `vrx_spectrum_addrs(ch)`.
- **Tweede radio** (`AudioYaesu2` / `YaesuState2` / `YaesuMemoryData2`): gegate door `Yaesu2Enable` (default uit) via `yaesu2_addrs()`, exact zoals slot-0 Yaesu `YaesuEnable` + `yaesu_addrs()` gebruikt.

Omdat de default van elke gate **uit** is, ontvangt een v2.1.x-client (die nooit `VrxEnable*` / `Yaesu2Enable` stuurt) geen van de `0x21`–`0x29` packet-types: geen parse-fouten, geen log-spam, geen verspilde bandbreedte.

### Aanvullende message- en control-types (referentie)

De onderstaande additieve types zijn geïntroduceerd in v2.0.3–v2.4.2 en worden per client gegate/genegotieerd; ze staan hier voor de volledigheid naast de hoofdtabellen hierboven.

**Server → client packet-types:**

| ID | Naam | Toelichting |
|----|------|-------------|
| 0x1C | SmeterSig | RX1 S-meter "Sig" (peak-hold)-bron. Zelfde 6-byte layout als `S-meter` (0x09); welke bronnen streamen wordt gekozen met `SmeterSources` (0x64). |
| 0x1D | SmeterMaxBin | RX1 S-meter "MaxBin" (sterkste FFT-bin)-bron. |
| 0x1E | SmeterRx2Sig | RX2 "Sig"-bron. |
| 0x1F | SmeterRx2MaxBin | RX2 "MaxBin"-bron. |
| 0x20 | AmplitecPowerTable | Amplitec per-band power-cap-tabel push (`AmplitecPowerTablePacket`, SIZE 22). |
| 0x2A | FrequencyVrxActual | Werkelijke VRX-luisterfrequentie na snappen / SAM auto-tune (server-echo, per `vrx_id`). |
| 0x2B | TxFilterBand | TX-modulatiefilter-band (low/high-randen) push (`TxFilterBandPacket`, SIZE 12). |
| 0x2C | YaesuControl | Getypt Yaesu-control-kanaal (SIZE 8; 12 met een volgnummer van een client van v2.13, zie Control Packet). |
| 0x2D | YaesuFeature | Yaesu DSP-feature-state-snapshot (toggles/levels/freqs; SIZE 33). |
| 0x2E | YaesuPresence | Yaesu radio-aanwezigheid (geconfigureerd + actief) per slot, plus een poort-probleemcode per slot: 0 = niets te melden, 1 = de COM-poort wordt vastgehouden door een ander programma, 2 = de COM-poort bestaat niet (SIZE 11; de twee probleem-bytes zijn additief; de 8-byte-vorm van een oudere peer leest als probleem 0, de 10-byte-vorm als geconfigureerd = aanwezig en niet ingesteld). Byte 10: bit 0/1 = slot geconfigureerd, bit 2 = de ontvangstniveaus van de radio's zijn ingesteld volgens de installatiegids, dus gebruiken clients de kleine ontvangstcorrectie (2.13.1; een oudere server leest als niet ingesteld), bit 3 = de server past de ontvangstversterking van elke radio zelf toe, dus voegt een client geen eigen correctie toe (2.14.2; een oudere server leest als niet, en dan corrigeert de client zoals voorheen). Een server die bit 3 zet, zet bit 2 altijd: een oudere client, die bit 3 niet leest, legt dan alleen de kleine correctie op de versterking van de server. |

**Control-waarden (client ↔ server):**

| ID | Naam | Waarden | Beschrijving |
|----|------|---------|--------------|
| 0x64 | SmeterSources | bitmask | Welke S-meter-bron-packets (Sig / Avg / MaxBin) de server streamt. |
| 0x65 | DxSpotsEnabled | 0/1 | Per-client DX-cluster-spot-stream aan/uit (default aan). |
| 0x75 | VrxAudioRate | 0=NB,1=WB,2=Auto | VRX1 audio-bandbreedte-mode. |
| 0x76 | VrxSamAutoTune | 0/1 | VRX1 SAM auto-tune-naar-carrier. |
| 0x77 | VrxSamAutoTune2 | 0/1 | VRX2 SAM auto-tune-naar-carrier. |
| 0x78 | TxFilterLow | Hz (u16) | TX-modulatiefilter lage rand. |
| 0x79 | TxFilterHigh | Hz (u16) | TX-modulatiefilter hoge rand. |
| 0x7A | VrxAudioRate2 | 0=NB,1=WB,2=Auto | VRX2 audio-bandbreedte-mode. |
| 0x90 | ThetisTxeq | 0/1 | Bypass/herstel Thetis TX-EQ tijdens afspelen van opgenomen audio. |

### Protocol-toevoegingen (v2.5.0)

Wire-protocol `VERSION` blijft **3** in v2.5.0. De toevoegingen zijn (a) twee trailing-velden op het bestaande `YaesuState`-packet, (b) vijf nieuwe `ControlId`-waarden, en (c) één heartbeat-statusvlagbit. Alle zijn additief en interoperabel met elke v2.4.x-peer.

#### `YaesuState` (0x17) trailing-velden

`YaesuStatePacket` kreeg twee trailing-velden, gedeserialiseerd met per-veld lengte-guards (`if buf.len() > pos`), zodat een korter v2.4.x-packet nog steeds parse't en de ontbrekende velden defaulten naar nul/false:

| Veld | Type | Betekenis |
|-------|------|-----------|
| `hi_swr` | bool (u8) | Hoog-SWR-alarmstatus. Beide radio's via hun eigen Hi-SWR-vlag: FT-991A via `RI0` (FT-991A CAT OM 1711-D), FTX-1 via de `RI` P2-vlag (zie §Yaesu). Stuurt de client-side waarschuwingstoon aan. |
| `tx_power_max` | u8 | Maximum TX-vermogen van de radio voor de huidige band (0 = onbekend). Gelezen uit de HF/50/144/430-MHz max-vermogens-EX-menu's bij verbinden; de client klemt het TX-vermogens-sliderbereik hierop. |

`YaesuState2` (0x26, slot 1) draagt de identieke layout.

#### Nieuwe ControlId-waarden

| ID | Naam | Waarden | Beschrijving |
|----|------|--------|-------------|
| 0x91 | Rx1Enable | 0/1 | RX1-audio-abonnement aan/uit. **Default aan** op de server, zodat een oudere client die dit nooit stuurt RX1-audio blijft krijgen. Een client die alleen VRX gebruikt zet dit op 0 om de RX1-audiostroom te stoppen (bandbreedte sparen). Dit is het mechanisme achter het onafhankelijke-audio-per-kanaal-feature. |
| 0x92 | YaesuStateEnable | 0/1 | Slot-0 **status/bediening**-abonnement, los van audio. Bij 1 ontvangt de client `YaesuState` + geheugen + feature-pushes **zonder** de audiostroom: de "audio dempen, bedieningsvenster live houden"-splitsing. |
| 0x93 | Yaesu2StateEnable | 0/1 | Slot-1 spiegel van `YaesuStateEnable`. |
| 0x94 | YaesuPowerOnOff | 0/1 | Slot-0 aan/stand-by. 1 → CAT `PS1;` (aan), 0 → `PS0;` (stand-by). Alleen FT-991A; de FTX-1 verliest zijn USB-verbinding bij power-off, dus de client toont dit alleen voor de 991A. |
| 0x95 | Yaesu2PowerOnOff | 0/1 | Slot-1 spiegel van `YaesuPowerOnOff`. |
| 0x96 | YaesuCatMonitor | - | **Gereserveerd, no-op.** Binnen de v2.7.0-cyclus toegevoegd en weer teruggetrokken: de CAT-monitor is een diagnose-hulpmiddel (hij zet Auto Information aan en vermenigvuldigt de serverlog) en is bereikbaar met `THETISLINK_CAT_MONITOR=1` op de server. De server accepteert het id en negeert het. **Hergebruik deze byte niet**: een client uit de v2.7.0-periode kan hem nog sturen. |
| 0x97 | YaesuReadMemoryTones | slot | Lees de CTCSS/DCS-toon van elk geheugenkanaal dat een tone-mode heeft. Een toon is een instelling van het *actieve* kanaal, dus de radio loopt die kanalen langs en keert terug; een expliciete actie, nooit onderdeel van de gewone geheugenuitlezing. Waarde = slot (0 = radio 1, 1 = radio 2). |
| 0x98 | FullSpectrumEnabled | 0/1 | Stuur de volledige DDC-spectrumrij naast de uitgesneden weergave. **Standaard aan** op de server, zodat een v2.6.x-server die het id niet kent zijn oude gedrag houdt en een oudere client de rij blijft ontvangen. Uit halveert de spectrumbandbreedte per ontvangerketen ruwweg. Zie [Gedeelde volbandrij](#gedeelde-volbandrij-v270). |
| 0x99 | VrxSpectrumPan | met teken, stappen van 10 Hz (i16 als u16) | Verschuiving van het VRX1-spectrumvenster ten opzichte van de luisterfrequentie; een server die hem niet kent blijft op de luisterfrequentie centreren |
| 0x9A | VrxSpectrumPan2 | idem | Idem voor VRX2 |
| 0x9B | PaDriveWarning | bit 0: melding, bit 1: piep | Server -> client: de drive ging omhoog terwijl een PA buiten bereik kan versterken (RF2K-S zonder netwerk); de melding blijft tot de PA weer bereikbaar is |

#### Gedeelde volbandrij (v2.7.0)

Elke ontvangerketen produceert één volledige DDC-spectrumrij naast de uitgesneden weergave. Tot v2.7.0 ging die rij **alleen naar de RX-spectrumabonnees**, terwijl VRX1 op de RX1-DDC meelift en VRX2 op die van RX2: de rij die een VRX-venster nodig heeft is precies de rij die het RX-venster al ontvangt, geproduceerd door dezelfde processor in dezelfde frame-tick.

`SessionManager::full_row_clients(keten)` geeft nu de **vereniging** van de RX- en VRX-abonnees op die keten, gefilterd op `full_spectrum_enabled`. Gevolgen:

- **Eén rij per client per keten**, nooit één per venster. Een client met zowel het RX- als het VRX-venster open ontvangt dezelfde bytes één keer en routeert ze naar beide.
- Het geval waarin de rij **helemaal ontbrak** (VRX aan, RX-spectrum uit) is gedekt.
- De bestaande loss-gates gelden nog voor de gedeelde rij: overslaan boven 15 % verlies, elk tweede frame boven 5 %.
- Met `FullSpectrumEnabled = 0` wordt er op die keten geen rij gestuurd en bouwt elke waterval zich op uit zijn eigen uitsnede.

Dit is de enige wijziging in v2.7.0 die de **bandbreedte per client** verandert: met de rij aan kost een ontvangerketen de uitsnede plus een volledige rij (die rij wordt gedimensioneerd op de `spectrum_max_bins` van de client, afgetopt op `FULL_SPECTRUM_BINS`).

#### Gesplitste audio- vs. status-abonnement

De server houdt nu per slot een aparte **status**-adresset bij naast de audioset. `yaesu_state_addrs()` / `yaesu2_state_addrs()` bevatten elke client waar `state_enabled || yaesu_enabled` (audio impliceert dus status), terwijl `yaesu_addrs()` audio-only blijft. Status-/feature-/geheugen-sends richten zich op de statusset; de SSB-audiostroom op de audioset. Zo kan een client alleen op status abonneren (via `YaesuStateEnable`) en de audio dempen zonder de S-meter-/CAT-feed te verliezen.

#### Heartbeat `SINGLE_RECEIVER`-vlag

`ServerStateFlags` in de `HeartbeatAck` kreeg `SINGLE_RECEIVER = 1 << 4`, gezet als de server met **één** ontvanger is geconfigureerd (`rx2_present = false`). Het bit is **geïnverteerd** (gezet = enkel) zodat een all-zero vlagveld van een oudere server het standaard twee-ontvanger-gedrag behoudt. Clients die het bit zien, verbergen RX2 en VRX2 in de hele UI.

#### Heartbeat-vlaggen voor hpsdr-rs (v2.14.2)

`ServerStateFlags` kreeg twee bits voor de radiosoftware achter de TCI-verbinding van de server. De server zet ze in elke `HeartbeatAck`; de motor van de client (`sdr_remote_logic`) leest ze, voor desktop en telefoon allebei.

- `RADIO_IS_HPSDR_RS = 1 << 7`: de radiosoftware op de huidige TCI-verbinding is hpsdr-rs, herkend aan zijn `app_ex`-regel (zie [hpsdr-rs als TCI-bron](#hpsdr-rs-als-tci-bron-v2142)). De server leest het uit de identiteit van de verbinding, die met de verbinding gewist wordt. Clients noemen het radiotabblad dan naar hpsdr-rs en grijzen uit wat hpsdr-rs niet aanneemt: Thetis automatisch starten, APF, auto-AGC, diversity en VFO-sync (`sdr_remote_logic::radio_software`). Aan/uit blijft (sinds v2.14.3: `start;`/`stop;`, dat hpsdr-rs na 0.16.0 aanneemt); vasthouden stuurt dan geen `shutdown_ex` (`RadioControl::Shutdown`). Dat wordt gevraagd met de naam hieronder (`RADIO_NAMED_HPSDR_RS`, bit 8), één keer bij het begin van de druk, zodat een verbinding die wegvalt of een vlag die halverwege omslaat van vasthouden geen afsluiten maakt. Op de desktop begint een druk alleen als de knop erop omlaag gaat, en een druk die het scherm niet aaneengesloten zag (een ander tabblad, of meer dan 500 ms tussen twee frames) eindigt zonder iets te sturen. Alleen het klikbare deel van de knop telt, ook bij de PTT-knoppen die je vasthoudt (`primary_down_on`): in het geschoven tabblad van de radiosoftware (Thetis of hpsdr-rs) ligt de getekende knop deels onder de tabrij, en een druk daar is geen druk op de knop.
- `RADIO_NAMED_HPSDR_RS = 1 << 8`: de radiosoftware die de server in deze run het laatst op zijn TCI-verbinding zag, was hpsdr-rs. Dit is de naam die de schermen tonen terwijl de verbinding weg is, zoals het serverscherm zelf ook doet. Staat de verbinding, dan volgt de client voor de naam bit 7; is ze weg, dan neemt hij bit 8 over, en anders houdt hij de naam die hij in deze sessie het laatst zag.

Beide bits ontbreken bij een oudere server en bij Thetis; het tabblad heet dan Thetis.

---

## 6. Opus Codec Configuratie

### Narrowband (RX audio)

| Parameter | Waarde | Reden |
|-----------|--------|-------|
| Sample rate | 8 kHz | Narrowband, voldoende voor SSB/CW ontvangst |
| Kanalen | Mono | Een audiokanaal |
| Applicatie | VOIP | Geoptimaliseerd voor spraak |
| Bitrate | 12.800 bps; 20.000 bps zolang de bescherming tegen verlies aan staat | Onder ongeveer 18 kbps draagt Opus op narrowband geen bruikbare in-band redundantie (gemeten); 20 kbps geeft marge |
| Bandbreedte | Narrowband | Past bij 8 kHz |
| Frame duur | 20 ms | 160 samples per frame |
| FEC | Uit; aan zolang de verbinding van een luisteraar pakketten verliest | Redundantie gaat af van het geluid, dus hij gaat aan op gemeten verlies |
| DTX | Uit | Een ontvanger is nooit stil: ruis tussen de signalen is ook signaal |
| Verwacht verlies | 10% | Optimaliseert FEC-overhead |

### Wideband (TX audio)

| Parameter | Waarde | Reden |
|-----------|--------|-------|
| Sample rate | 16 kHz | Wideband, betere spraakkwaliteit voor TX |
| Kanalen | Mono | Een audiokanaal |
| Applicatie | VOIP | Geoptimaliseerd voor spraak |
| Bitrate | ~24 kbps | Wideband kwaliteit |
| Frame duur | 20 ms | 320 samples per frame |
| FEC | Aan | In-band Forward Error Correction |

### Constanten (`sdr-remote-core/src/lib.rs`)

| Constante | Waarde | Beschrijving |
|-----------|--------|-------------|
| `NETWORK_SAMPLE_RATE` | 8000 | Narrowband Opus rate |
| `NETWORK_SAMPLE_RATE_WIDEBAND` | 16000 | Wideband Opus rate |
| `DEVICE_SAMPLE_RATE` | 48000 | Audio device rate |
| `FRAME_DURATION_MS` | 20 | Opus frame duur |
| `FRAME_SAMPLES` | 160 | 8kHz x 20ms |
| `FRAME_SAMPLES_WIDEBAND` | 320 | 16kHz x 20ms |
| `DEVICE_FRAME_SAMPLES` | 960 | 48kHz x 20ms |
| `DEFAULT_PORT` | 4580 | Server UDP poort |
| `MAX_PACKET_SIZE` | 33000 | Max UDP packet grootte |
| `DEFAULT_SPECTRUM_BINS` | 8192 | Default spectrum bins |
| `MAX_SPECTRUM_SEND_BINS` | 32768 | Max spectrum bins per packet |
| `MAX_FFT_SIZE_K` | 512 | Grootste FFT size voor DDC I/Q, in K |
| `FULL_SPECTRUM_BINS` | 8192 | Full waterfall row bins |
| `DEFAULT_SPECTRUM_FPS` | 15 | Default spectrum FPS |

**Bandbreedte:** ~30 kbps per richting (narrowband RX), ~60 kbps totaal inclusief overhead.

---

## 7. Resampling

Alle resampling gebruikt **rubato SincFixedIn** met sinc interpolatie voor hoge audiokwaliteit.

### Parameters

| Parameter | Waarde |
|-----------|--------|
| Sinc lengte | 128 taps |
| Cutoff frequentie | 0.95 (relatief aan Nyquist) |
| Oversampling factor | 128 |
| Interpolatie | Cubic |
| Window functie | Blackman |

### Waarom SincFixedIn (en niet FftFixedIn)

`FftFixedIn` met slechts 320 input samples (16kHz x 20ms) heeft te weinig FFT-resolutie voor een goed anti-aliasing filter. Frequenties boven 4kHz vouwen terug als hoorbare artefacten. `SincFixedIn` met 128-punt sinc filter en Blackman window geeft schonere audio, onafhankelijk van de input frame grootte.

### Resample paden

| Pad | Van | Naar | Waar |
|-----|-----|------|------|
| Server RX (TCI -> client) | 48kHz (TCI) | 8kHz | TCI RX_AUDIO_STREAM -> Opus narrowband encoder |
| Server TX (client -> TCI) | 16kHz (Opus wideband) | 48kHz | Opus wideband decode -> TCI TX_AUDIO_STREAM |
| Client TX (48kHz mic) | 48kHz | 16kHz | Resample ratio 3:1 |
| Client TX (16kHz headset) | 16kHz | 16kHz | **1:1 (geen resample nodig)** |
| Client RX | 8kHz | Device rate (bv. 44.1kHz) | Opus decode -> Speaker playback |

---

## 8. PTT Veiligheid (6 lagen)

PTT-veiligheid is kritiek: een vastzittende zender kan schade veroorzaken aan de eindtrap en interfereert met andere gebruikers.

### Laag 1: PTT flag in elk audio packet

Elk audio packet (50x/sec) draagt de PTT-status in de flags byte. De server controleert deze bij elk ontvangen packet.

### Laag 2: Burst bij state change

Bij PTT aan/uit stuurt de client **5 kopieen** van het audio packet. Dit garandeert dat de server de state change ziet, zelfs bij packet loss.

### Laag 3: Packet timeout (2s)

Als de server **2 seconden lang geen packets** ontvangt terwijl PTT actief is, wordt PTT automatisch uitgeschakeld. Log level: WARN.

Dit was 500ms tot v2.11.1. Een netwerkwissel op een mobiel (van wifi naar 5G bijvoorbeeld) laat de pakketstroom langer haperen dan dat, ook als de verbinding zelf gewoon blijft bestaan, waardoor zenden tijdens zo'n wissel de zender elke keer losliet. Het venster is nu gelijk aan dat van laag 4, en dat is het moment waarop de client als weg geldt. Het loslaten gebeurt bij de eerstvolgende veiligheidscontrole nadat het venster voorbij is, en die lopen elke 100ms: in het slechtste geval staat de zender dus ongeveer 2,1 seconde aan na het wegvallen van het contact, niet precies 2. Welke van de twee regels in het log verschijnt zegt ook iets: die over de packets betekent dat de verbinding zelf nog leefde en alleen de audiostroom haperde.

### Laag 4: Heartbeat timeout (2s)

Als de server **2 seconden lang geen heartbeat** ontvangt, wordt de verbinding als verloren beschouwd en PTT wordt uitgeschakeld. Log level: ERROR (noodsituatie).

### Laag 5: PTT tail delay

Bij PTT loslaten wacht de server voordat PTT uitgeschakeld wordt via TCI (`TRX:0,false;`): de diepte van de jitter buffer (20 ms per frame) plus 10 ms, minstens 25 ms. Dit geeft de audio pipeline (jitter buffer + resampling) tijd om te draineren, zodat de laatste audio niet afgeknipt wordt.

### Laag 6: de sleutellijn van een Yaesu (v2.12.0)

De lagen 1 t/m 5 gaan over **MOX bij Thetis**. Een Yaesu die via CW gesleuteld
wordt, loopt daar niet langs: daar **is** de RTS-lijn de zender, en de radio heeft
geen eigen waakhond op die lijn; een RTS die hoog blijft, zendt. De netten zijn
daarom andere:

- de afspeelbuffer heeft een waakhond van 3 s op een sleutel die neer blijft, en
  die draait zowel in de afspeeldraad als in de veiligheidstik van 100 ms (als de
  draad vastloopt is een sleutel-neer juist waarop hij vastliep);
- een afscheid of een sessie-time-out laat de sleutel op, langs dezelfde weg als
  de PTT;
- mislukt een schrijfactie naar de lijn, dan wordt hij eerst expliciet laag gezet
  en dan pas losgelaten: een mislukte sleutel-**op** zou anders een zendende
  radio achterlaten waar niets meer naar kijkt;
- bij het afsluiten van de server gaan alle sleutellijnen laag **voordat** de
  menu's worden teruggezet, en het log zegt of dat de poort ook werkelijk bereikt
  heeft.

Alles wat naar een sleutellijn schrijft loopt via een kanaal met een lezer, zodat
twee schrijvers elkaar niet kunnen inhalen.

### Safety check loop

De server voert elke **100ms** een safety check uit (PTT timeouts + state polling) en elke **1 seconde** een sessie timeout check + reconnect poging.

---

## 9. TCI Protocol

TCI (Transceiver Control Interface) is een WebSocket-gebaseerd protocol ingebouwd in Thetis. Standaard op `ws://127.0.0.1:40001`.

### Stock vs fork TCI sub-protocol

ThetisLink praat TCI met zowel **stock Thetis v2.10.3.15** als de **PA3GHM fork**. Het basisprotocol is identiek, maar de fork voegt een `_ex` extensielaag toe die ThetisLink gebruikt wanneer beschikbaar, inclusief de `rx_only_ex` preventieve TX-inhibit (TL2-3+) en de wideband-IQ extensie (TL2-1).

**Capability-negotiation:** bij verbinden vraagt de client `tci_caps_ex;` op. Met de fork (en de "ThetisLink extensions" Setup-checkbox aan) antwoordt Thetis met een lijst van ondersteunde `_ex` capabilities (`auto_recenter_ex`, `rx_filter_preset_ex`, `ddc_sample_rate_ex`, `diversity_ex`, ...). Stock Thetis implementeert `tci_caps_ex` niet en het verzoek timet uit → ThetisLink valt terug op stock-mode gedrag.

| Feature | Stock TCI | Fork TCI (`_ex`) |
|---------|-----------|------------------|
| Capability discovery | n.v.t. | `tci_caps_ex;` retourneert ondersteunde extensies |
| CTUN auto-recenter | niet beschikbaar (geen recenter) | server-gedreven via `ZZCN`/`ZZCO` toggle, `auto_recenter_ex` alleen advertentie (geen command, geen push) |
| RX filter preset (F1..VAR2/NONE) | niet beschikbaar | `rx_filter_preset_ex` push + set |
| DDC sample rate | globaal, `IQ_SAMPLERATE` | per-RX, `ddc_sample_rate_ex:<rx>,<rate>;` |
| Max IQ rate | 384 kHz | 1536 kHz |
| Diversity auto-null | client-side sweep | server-side Smart/Ultra in DSP |
| Diversity live circle | n.v.t. | `diversity_phase_ex` / `diversity_gain_ex` push tijdens sweep |
| TX profile name push | n.v.t. | `tx_profiles_ex` / `tx_profile_ex` push |
| Server-initiated shutdown | n.v.t. | `run_cat_ex:ZZBY;` |
| AllowZoomBelow2x gate | altijd toegestaan | gegate op SetupForm ControlId `0x63` |

**Gedrag voor de gebruiker:**
- Met de fork → geen apart CAT-proces nodig voor ThetisLink-interne besturing; alles loopt over de enige TCI WebSocket.
- Zonder de fork → ThetisLink werkt nog steeds maar verliest de fork-only features hierboven (DDC > 384 kHz, server-side recenter, filter preset readback, live diversity circle).
- **Externe CAT clients** (logging software, N1MM, etc.) verbinden rechtstreeks met de Thetis CAT TCP server: onafhankelijk van welke TCI-mode ThetisLink gebruikt. Zie §10.

### Verbinding

1. WebSocket connect naar Thetis TCI server
2. Wacht op `READY;` melding
3. Subscribe op sensors: `RX_SENSORS_ENABLE:true,100;`, `TX_SENSORS_ENABLE:true,100;`
4. Start audio: `AUDIO_SAMPLERATE:48000;`, `AUDIO_START:0;`, `AUDIO_START:1;`
5. Start IQ: `IQ_SAMPLERATE:{rate};`, `IQ_START:0;`

### Push-based State Updates (text messages)

| TCI notification | Beschrijving | Mapped state |
|-----------------|-------------|-------------|
| `vfo:0,0,freq;` | VFO-A frequentie | vfo_a_freq |
| `vfo:0,1,freq;` / `vfo:1,0,freq;` | VFO-B frequentie (RX2); met hpsdr-rs alleen `vfo:1,0` | vfo_b_freq |
| `modulation:0,mode;` | Operating mode RX1 | vfo_a_mode |
| `modulation:1,mode;` | Operating mode RX2 | vfo_b_mode |
| `trx:0,bool;` | TX actief | tx_active |
| `drive:0,val;` | Drive level | drive_level |
| `rx_filter_band:0,lo,hi;` | RX1 filter grenzen | filter_low_hz, filter_high_hz |
| `rx_filter_band:1,lo,hi;` | RX2 filter grenzen | rx2_filter_low/high |
| `dds:0,freq;` | DDC center frequentie RX1 | dds_freq[0] |
| `dds:1,freq;` | DDC center frequentie RX2 | dds_freq[1] |
| `rx_channel_sensors:R,C,dBm;` | S-meter (dBm) | smeter |
| `tx_sensors:R,mic,pwr,peak,swr;` | TX telemetrie | fwd_power, swr |
| `start;` / `stop;` | Thetis start/stop | thetis_starting |
| `mon_enable:bool;` | TX Monitor | mon_on |
| `agc_mode:R,mode;` | AGC mode | agc_mode |
| `agc_gain:R,gain;` | AGC gain | agc_gain |
| `rit_enable:R,bool;` | RIT | rit_enable |
| `rit_offset:R,hz;` | RIT offset | rit_offset |
| `xit_enable:R,bool;` | XIT | xit_enable |
| `xit_offset:R,hz;` | XIT offset | xit_offset |
| `sql_enable:R,bool;` | Squelch enable | sql_enable |
| `sql_level:R,level;` | Squelch level | sql_level |
| `rx_nb_enable:R,bool;` | Noise Blanker | nb_enable |
| `cw_keyer_speed:speed;` | CW keyer snelheid | cw_keyer_speed |
| `vfo_lock:bool;` | VFO lock | vfo_lock |
| `rx_bin_enable:R,bool;` | Binaural | binaural |
| `rx_apf_enable:R,bool;` | Audio Peak Filter | apf_enable |
| `tx_profiles_ex:names;` | TX profiel namen (lijst) | tx_profile_names |
| `tx_profile_ex:name;` | Actief TX profiel naam | tx_profile_name |
| `rx_channel_enable:R,C,bool;` | RX channel enable | - |
| `volume:db;` | Master volume | - |

### Binary Streams

| Stream type | Type code | Data |
|------------|-----------|------|
| `IQ_STREAM` | 0 | Complex float32 I/Q pairs |
| `RX_AUDIO_STREAM` | 1 | PCM int16/int32/float32 |
| `TX_AUDIO_STREAM` | 2 | PCM int16/int32/float32 |
| `TX_CHRONO` | 3 | Server stuurt TX audio als response |

TCI binary header: 16 x u32 = 64 bytes. Stream type op offset 24, sample format op offset 8 (0=int16, 2=int32, 3=float32).

### Commando's via TCI

| Actie | TCI commando |
|-------|-------------|
| PTT aan/uit | `TRX:0,true;` / `TRX:0,false;` |
| VFO-A freq | `VFO:0,0,{freq};` |
| VFO-B freq | `VFO:0,1,{freq};` |
| Mode | `MODULATION:0,{mode_str};` |
| Drive | `DRIVE:0,{val};` |
| Filter | `RX_FILTER_BAND:0,{lo},{hi};` |
| NR | `RX_NB_ENABLE:0,{bool};` |
| ANF | `RX_ANF_ENABLE:0,{bool};` |
| Tune | `TUNE:0,{bool};` |
| Monitor | `MON_ENABLE:{bool};` |
| AGC mode | `AGC_MODE:{R},{mode};` |
| AGC gain | `AGC_GAIN:{R},{gain};` |
| RIT | `RIT_ENABLE:{R},{bool};` / `RIT_OFFSET:{R},{hz};` |
| XIT | `XIT_ENABLE:{R},{bool};` / `XIT_OFFSET:{R},{hz};` |
| Squelch | `SQL_ENABLE:{R},{bool};` / `SQL_LEVEL:{R},{level};` |
| NB | `RX_NB_ENABLE:{R},{bool};` |
| CW speed | `CW_KEYER_SPEED:{speed};` |
| VFO lock | `VFO_LOCK:{bool};` |
| Binaural | `RX_BIN_ENABLE:{R},{bool};` |
| APF | `RX_APF_ENABLE:{R},{bool};` |

### hpsdr-rs als TCI-bron (v2.14.2)

De server praat ook met hpsdr-rs, een TCI-server voor HPSDR-radio's. Er is één toets: de `app_ex`-regel die hpsdr-rs bij het verbinden stuurt, met de naam `hpsdr-rs` (`SdrIdentity::is_hpsdr_rs` in `tci_parser.rs`). Een versie zonder die regel leest als Thetis. De identiteit wordt met de verbinding gewist. De server meldt het aan de clients met `RADIO_IS_HPSDR_RS` en `RADIO_NAMED_HPSDR_RS` (zie [Heartbeat-vlaggen voor hpsdr-rs](#heartbeat-vlaggen-voor-hpsdr-rs-v2142)).

- **RX2 op de extra ontvanger.** Thetis houdt RX2 op VFO B van ontvanger 0 (`vfo:0,1`). hpsdr-rs heeft er een eigen ontvanger voor, waarvan VFO A RX2 is (`vfo:1,0`); zijn `vfo:0,1` is VFO B van de hoofdontvanger. Met hpsdr-rs stuurt de server de RX2-frequentie dus als `VFO:1,0,<hz>;`, negeert hij een binnenkomende `vfo:0,1`, en volgt hij RX2 op `rx_channel_enable:1,0` (`SdrIdentity::rx2_vfo`). Zodra hij hpsdr-rs herkent, vraagt hij `VFO:1,0;`, omdat de toestandsdump bij het verbinden `vfo:0,1` al vóór `app_ex` gaf.
- **Voorsprong in de TX-ring.** Aan het begin van een over bouwt de TX-ring voor hpsdr-rs 130 ms op voordat het eerste verzoek om TX-audio een antwoord krijgt (`HPSDR_TX_LEAD_MS` in `tci.rs`). hpsdr-rs vraagt tot wat het heeft plus wat het vroeg op 100 ms komt; met 130 ms gaan de eerste 100 ms meteen en blijven er 30 ms in de ring. Dat kost 130 ms vertraging aan het begin van een over. Tot de voorsprong staat, wacht het eerste verzoek hooguit 230 ms (de voorsprong plus `TX_HOLD_MAX`), ruim onder de 500 ms waarna hpsdr-rs opnieuw vraagt. Thetis houdt zijn eigen voorsprong en krijgt er hier geen.
- **TX-audio alleen met onze PTT.** De server beantwoordt een verzoek om TX-audio (`TX_CHRONO`) alleen zolang een ThetisLink-client de PTT vasthoudt; dat geldt voor elke radiosoftware. Is de zender op de radiosoftware zelf gesleuteld, of door een ander programma, dan krijgt het verzoek geen antwoord, ook geen stilte. De reden is hpsdr-rs: dat vraagt ook om audio als het zelf gesleuteld is, en in zijn bron Auto wint elk antwoord, ook stilte, van zijn eigen microfoon. Zonder antwoord houdt het zijn microfoon.

---

## 10. Legacy CAT Referentie (historisch)

Eerdere ThetisLink versies (≤ v1.x) gebruikten een parallelle TCP CAT-verbinding naast TCI voor commando's die TCI niet ondersteunde. **ThetisLink v2.0.0 heeft het CAT-pad volledig verwijderd**: alle radio-besturing loopt via de enkele TCI WebSocket uit §9. De ZZ-commando lijst hieronder blijft staan als Thetis-CAT-referentie voor gebruikers die externe CAT-clients (logging-software, N1MM, etc.) direct aan de Thetis CAT-server koppelen (Thetis Setup → Serial/Network/Midi CAT → Network → TCP/IP CAT Server).

| ZZ commando | TCI-tegenhanger gebruikt door ThetisLink v2.0.3 |
|-------------|-------------------------------------------------|
| `ZZLA` / `ZZLB` (RX1/RX2 AF volume) | `volume` / `rx_volume:1,...` |
| `ZZBY` (shutdown) | `run_cat_ex:ZZBY;` (alleen server-initiated) |
| `ZZCT` (CTUN) | `rx_ctun_ex` push + `rx_ctun_ex:rx,enabled;` set |
| `ZZPS` (power) | `start;` / `stop;` |
| `ZZTP` (TX profiel) | `tx_profile_ex` push + `tx_profile_ex:name;` |
| `ZZTX` (PTT) | `trx:0,true;` / `trx:0,false;` |
| `ZZFA` / `ZZFB` (VFO A/B freq) | `vfo:0,0,Hz;` / `vfo:0,1,Hz;` |
| `ZZMD` / `ZZME` (RX1/RX2 mode) | `modulation:0,mode;` / `modulation:1,mode;` |
| `ZZRM1`/`ZZRM2`/`ZZRM5` (S-meter / TX power) | TCI binair `MeterPacket` push |
| `ZZPC` (drive) | `drive:0,level;` |
| `ZZNE`/`ZZNV` (NR level RX1/RX2) | `rx_nr_enable_ex:0/1,enabled,level;` |
| `ZZNT`/`ZZNU` (ANF RX1/RX2) | `rx_anf_enable:0/1,bool;` |
| `ZZFL`/`ZZFH` / `ZZFS`/`ZZFR` (filter low/high) | `rx_filter_band:0/1,low,high;` |
| `ZZVS2` (VFO swap) | `vfo_swap_ex;` (stock-supported, geen cap geadverteerd) |

De enige CAT-achtige escape-hatch in v2.0.3 is `run_cat_ex:<ZZ-cmd>;` over TCI: dit is een TCI-only relay die Thetis vraagt een ZZ-commando uit te voeren op de eigen interne CAT-parser (response komt terug via TCI). Door de server gebruikt voor specifieke operaties zoals `ZZCN0/ZZCN1` (CTUN auto-recenter) en `ZZBY` (Thetis shutdown).

---

## 11. Jitter Buffer

Adaptieve jitter buffer gebaseerd op RFC 3550 jitter-schatting met dual-alpha EMA.

### Werking

1. **Push:** Ontvangen packets worden gesorteerd op volgnummer in een `BTreeMap`
2. **Pull:** Frames worden in volgorde afgeleverd, een per 20ms playout tick
3. **Initialisatie:** Wacht tot `target_depth` frames gebufferd zijn voordat playout begint
4. **Missende frames:** Triggert Opus FEC (Forward Error Correction) of PLC (Packet Loss Concealment)
5. **Late packets:** Worden verworpen als het volgnummer al gepasseerd is

### Configuratie

| Parameter | Waarde | Beschrijving |
|-----------|--------|--------------|
| min_depth | 3 frames | Minimaal 60ms buffer |
| max_depth | 20 frames | Maximaal 400ms buffer (mobiele netwerken) |
| initial_fill | 25 frames | Grace period na init/reset |

### Jitter schatting (dual-alpha EMA)

```
ts_diff_ms = (packet.timestamp - last_timestamp) / 8.0    // 8kHz sample rate
arrival_diff = packet.arrival_ms - last_arrival_ms
deviation = |arrival_diff - ts_diff_ms|
alpha = if deviation > jitter_estimate { 0.25 } else { 1/16 }  // Snel omhoog, langzaam omlaag
jitter_estimate += (deviation - jitter_estimate) * alpha
```

De dual-alpha aanpak zorgt ervoor dat de buffer onmiddellijk groeit bij een latency-spike (4G in tunnel) maar langzaam krimpt wanneer het netwerk stabiliseert. Voorkomt hakkelen zonder onnodige latency op LAN.

### Spike peak hold

Naast de EMA jitter schatting is er een spike peak hold met instant attack en ~1 minuut exponentieel verval:

```
if deviation > spike_peak:
    spike_peak = deviation          // instant attack
else:
    spike_peak *= 1.0 - (1.0 / 3000.0)  // Bij 50 pkt/sec: 3000 = 1 minuut decay
```

Target depth gebruikt de hogere van jitter_estimate en spike_peak:

```
desired = (max(jitter_estimate, spike_peak) / 15.0) + 2
target_depth = clamp(desired, min_depth, max_depth)
```

### Overflow recovery

Bij variabele netwerken (WiFi, 4G/5G) kunnen packets in bursts aankomen waardoor de buffer volloopt. Omdat playout rate == arrival rate (beide 50 frames/sec) draineert de buffer niet vanzelf terug naar target depth.

**3-delige oplossing:**
1. **`pull()` geleidelijke recovery:** Als `depth > target_depth + 4`, drop 1 frame per pull(). Spreidt recovery over meerdere ticks: geen hoorbare klik/stutter.
2. **`push()` harde limiet:** `max_depth + 10`: voorkomt extreme opbouw.
3. **Underflow recovery:** Bij lege buffer pauzeert playout (`refilling = true`) tot buffer weer op target depth zit.

### Sequence wrapping

32-bit volgnummers met correcte wraparound detectie:
```rust
fn is_seq_before(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) > 0x8000_0000
}
```

---

## 12. Client UI

De desktop client gebruikt **egui** (via eframe) voor een cross-platform GUI.

### Scherm indeling

```
┌─────────────────────────────────┐
│  ThetisLink                     │
├─────────────────────────────────┤
│  Server: [192.168.1.2:4580]     │
│  Status: Connected              │
├─────────────────────────────────┤
│         ┌─────────┐             │
│         │   PTT   │             │
│         └─────────┘             │
│    (muis of spatiebalk)         │
├─────────────────────────────────┤
│  14.345.000 Hz  S9+10 / TX 50W │
│  Stap: [100] [1k] [10k] [100k] │
│  Mode: [LSB] [USB] [AM] [FM]   │
│  M1  M2  M3  M4  M5  [Save]    │
├─────────────────────────────────┤
│  [POWER ON]  [NR2]  [ANF] [AGC]│
│  [MON] [TUNE] [NB] [APF] [BIN] │
│  TX Profile: [Normaal]          │
│  Drive:  ═══════●══  75%       │
│  AGC: Fast  Gain: 80           │
│  RIT: +150 Hz  XIT: OFF        │
│  SQL: 50  CW: 25 WPM           │
├─────────────────────────────────┤
│  RX Volume: ────●────── 20%    │
│  TX Gain:   ──────●──── 50%    │
├─────────────────────────────────┤
│  MIC: ████████░░░░░░ -12 dB    │
│  RX:  ██████░░░░░░░░ -18 dB    │
├─────────────────────────────────┤
│  RTT:        12 ms              │
│  Jitter:     2.3 ms             │
│  Buffer:     3 frames           │
│  RX packets: 14523              │
└─────────────────────────────────┘
```

### Thetis Controls

Alle controls zijn bidirectioneel: server ontvangt push updates via TCI en broadcast naar alle clients.

| Control | UI element | Gedrag |
|---------|-----------|--------|
| **Power** | Toggle knop | Groen = aan, rood = uit |
| **NR** | Cycle knop | Klik: OFF -> NR1 -> NR2 -> NR3 -> NR4 -> OFF |
| **ANF** | Toggle knop | Gehighlight wanneer actief |
| **AGC (TX)** | Toggle knop | TX Automatic Gain Control aan/uit |
| **TX Profile** | Toggle knop | Wisselt tussen profielen, toont naam |
| **Drive** | Slider | 0-100% |
| **Monitor** | Toggle knop | TX Monitor aan/uit |
| **Tune** | Toggle knop | Thetis TUNE |
| **AGC Mode** | Cycle knop | OFF/Long/Slow/Med/Fast/Custom |
| **AGC Gain** | Slider | -20..120 dB (vanaf 0 tegen een server van voor 2.14.2) |
| **RIT** | Toggle + offset | Enable + Hz offset |
| **XIT** | Toggle + offset | Enable + Hz offset |
| **SQL** | Toggle + level | Squelch enable + level (0-140) |
| **NB** | Toggle knop | Noise Blanker |
| **CW Speed** | Slider | 1-60 WPM |
| **VFO Lock** | Toggle knop | VFO vergrendeling |
| **Binaural** | Toggle knop | Binaural mode |
| **APF** | Toggle knop | Audio Peak Filter |
| **Diversity** | Panel | Enable, ref, source, gain, phase |

### PTT bediening

- **Muisklik:** Indrukken op PTT knop = TX, loslaten (overal) = RX
- **Spatiebalk:** Ingedrukt houden = TX, loslaten = RX
- PTT knop kleurt **rood** tijdens TX

### S-meter / TX Power Indicator

De meter bar is context-afhankelijk op basis van PTT status:
- **RX:** S-meter op de 0-228 displayschaal (S0=0, S9=108, S9+60=228; server stuurt dBm×10). Groen tot S9, rood boven S9.
- **TX:** Forward power bar met 0-100W schaal. Volledig rood.

### Configuratie bestand

`thetislink-client.conf` naast het executable, key=value formaat:

```
server=192.168.1.2:4580
password=MijnGeheim
volume=0.20
tx_gain=0.50
input_device=Microphone (RODE NT-USB)
output_device=Speakers (Realtek(R) Audio)
mem1=3630000,0
mem2=7073000,0
mem3=14345000,1
spectrum_enabled=false
catsync_fav=UTwente|https://websdr.ewi.utwente.nl:8901/
catsync_fav=KiwiSDR|https://kiwisdr.example.com:8073/
```

| Sleutel | Beschrijving | Default |
|---------|-------------|---------|
| `server` | Server adres:poort | `127.0.0.1:4580` |
| `password` | Server wachtwoord (verplicht, obfuscated na opslaan) | leeg |
| `volume` | RX volume 0.0-1.0 | `0.2` |
| `tx_gain` | TX gain als factor: 0 (uit), of 0,063-31,6 (-24 tot +30 dB) | `0.5` |
| `input_device` | Microfoon device naam (exact match) | (systeem default) |
| `output_device` | Speaker device naam (exact match) | (systeem default) |
| `memN` | Geheugen N: frequentie_hz,mode (N=1-5) | leeg |
| `spectrum_enabled` | Spectrum display aan/uit | `false` |
| `catsync_fav` | Een favoriete WebSDR/KiwiSDR als `label\|url`, één regel per favoriet | geen |

**TX Profiles:** de profiellijst is die van de radiosoftware zelf, ontvangen via `tx_profiles_ex`; zonder die lijst biedt de client geen profielkeuze. Een regel `tx_profiles=` van een oudere versie blijft in het bestand staan, maar wordt niet meer gelezen.

### Embedded WebSDR/KiwiSDR WebView

Op Windows biedt de desktop client een geintegreerd WebView-venster (via `wry`, Win32 + WebView2) waarmee websdr.org- en KiwiSDR-ontvangers direct vanuit ThetisLink te bedienen zijn.

- **Frequentiesync:** Tuning in ThetisLink stuurt (debounced, 500ms) de frequentie door via JavaScript-injectie
- **Auto-detectie:** SDR-type (websdr.org of KiwiSDR) wordt automatisch herkend
- **TX mute:** Bij PTT wordt het WebSDR-geluid onmiddellijk gedempt via JavaScript (geen netwerkvertraging)
- **Favorieten:** Persistente lijst in config bestand
- **Spectrum zoom:** Bij openen wordt het WebSDR-spectrum automatisch naar maximale zoom ingesteld

---

## 13. Server Architectuur

### Opstart

```bash
ThetisLink-Server.exe --tci ws://127.0.0.1:40001
```

De server verbindt via de enkele TCI WebSocket met Thetis voor audio, IQ en alle commando's. Er is geen aparte CAT verbinding (verwijderd in v2.0.0).

### Sessie Management

De server ondersteunt **meerdere gelijktijdige clients** met single-TX arbitratie.

- Meerdere clients kunnen tegelijk verbinden en RX audio ontvangen
- TX (PTT) is first-come-first-served: eerste client die PTT indrukt krijgt de TX lock
- Andere clients ontvangen een `PttDenied` packet
- Bij disconnect of timeout: TX lock wordt vrijgegeven
- Session timeout: **15 seconden** zonder activiteit (mobiele resilience)
- Bij nieuwe client: jitter buffer en Opus decoder worden gereset

### Connect flow

1. Client stuurt eerste Heartbeat naar server adres
2. Server stuurt AuthChallenge -> client antwoordt met AuthResponse (HMAC-SHA256) met een eigen nonce erachter; de server leidt K = HKDF-SHA256(wachtwoord, beide nonces) af en hangt een bewijs HMAC(K, label‖beide nonces) achter zijn AuthResult. De client leidt dezelfde K af, controleert het bewijs, en weigert een server die geen of een verkeerd bewijs geeft (sinds v2.13; een oudere client wordt nog toegelaten, zonder sleutel)
3. Als TOTP ingeschakeld: Server stuurt AuthResult(2) + TotpChallenge -> client toont invoerveld -> client stuurt TotpResponse
4. Server registreert client sessie (`TouchResult::NewClient`)
5. Server reset jitter buffer + decoder
6. Server antwoordt met HeartbeatAck (+ de capabilities van de server)
7. Client markeert verbinding als "Connected" bij ontvangst HeartbeatAck

### Disconnect flow (timeout)

1. Client ontvangt geen HeartbeatAck EN geen audio pakketten langer dan **max(6s, rtt x 8)**; tijdens het zenden geen HeartbeatAck langer dan **3 s** (sinds v2.13, met een waarschuwingstoon)
2. Client markeert als "Disconnected" maar buffer draineert via PLC zodat audio vloeiend hervat als pakketten terugkomen
3. Server merkt timeout na **15 seconden** en verwijdert sessie

### Packet loss tracking

Client berekent loss per heartbeat-window (500ms) met EMA smoothing (alpha=0.3):
```
raw_loss = (expected_packets - received_packets) / expected_packets x 100
smoothed_loss = smoothed_loss x 0.7 + raw_loss x 0.3
```

### Spectrum throttling bij packet loss

Server past spectrum FPS per client aan op basis van gerapporteerde loss:
- **0-5% loss:** Normale FPS
- **5-15% loss:** Halve FPS (skip every other frame)
- **>15% loss:** Spectrum gepauzeerd: audio heeft prioriteit
- Sinds v2.14.2 tellen een over op de radiosoftware zelf en een TUNE niet als verlies (de server zet dan `RADIO_ON_AIR` op de S-meterpakketten, zie hieronder), dus daar pauzeert het spectrum niet.

### Server-side CTUN auto-recenter (fork)

Met de PA3GHM fork ingeschakeld en `auto_recenter_ex` aangekondigd in `tci_caps_ex` neemt de **TL-server CTUN-recentering over**. De capability-vlag is uitsluitend een advertentie: er is geen `auto_recenter_ex:` command handler in Thetis en geen `pan_ex` push-contract. De server polt VFO/DDC-state en toggelt CTUN om Thetis te dwingen de bandscope op de huidige VFO te hercentreren.

- **Trigger-evaluatie** (`ctun_recenter::evaluate_trigger`): de server controleert per-RX of de VFO de safety-band van het zichtbare spectrum verlaat, gegate op `effective_zoom`, `vfo_freq`, `dds_freq`, `ddc_sample_rate` en `tx_active`. PTT (lokaal of extern `thetis_tx_active`) blokkeert recenter.
- **Recenter-actie**: een korte CTUN UIT/AAN burst getoggeld via de TCI `run_cat_ex` relay:
  - **RX1**: `ZZCN0` → 50 ms → `ZZCN1`
  - **RX2**: `ZZCO0` → 50 ms → `ZZCO1` (let op: **niet** `ZZCP`, dat is compander)
  - Tijdens de burst is een 200 ms `recentering` vlag per RX gezet zodat een tweede trigger de toggle niet kan onderbreken.
- **Gating**: alleen actief wanneer de fork `auto_recenter_ex` adverteert. De **AllowZoomBelow2x** SetupForm-checkbox (ControlId `0x63`) is de per-client setup-vink die regelt of sub-2× zoom is toegestaan terwijl recenter aan staat (smear trade-off).
- **Band-switch detectie**: VFO-sprongen groter dan de DDC-bandbreedte forceren CTUN re-enable (Thetis kan CTUN per band intern droppen).
- **Stock fallback**: zonder `auto_recenter_ex` slaat de server recenter volledig over. De client kan het zichtbare venster nog steeds handmatig scrollen/pannen; er is geen automatische recenter tegen stock v2.10.3.15.
- **hpsdr-rs** (sinds 2.15.0): dezelfde trigger en burst voor **alleen RX2**, verstuurd als `rx_ctun_ex:1,false;` → 50 ms → `rx_ctun_ex:1,true;` (uit centreert hpsdr-rs de DDC van zijn extra ontvanger op de VFO; weer aan blijft hij daar). De server zet CTUN van RX2 ook aan zodra hpsdr-rs zich meldt (`app_ex`, dat na READY komt), met de logregel `TCI: hpsdr-rs: ThetisLink keeps CTUN on for RX2 ...`. RX1 blijft aan hpsdr-rs: die neemt geen `rx_ctun_ex` voor ontvanger 0. De weg per ontvanger staat in `ctun_recenter::ctun_route`. De DDC-rate van RX2, die bij hpsdr-rs los van RX1 kan staan, komt uit de kop van zijn IQ-berichten (`iq_samplerate` is die van ontvanger 0).

---

## 14. Audio Pipeline

### Ring buffers

| Buffer | Capaciteit | Doel |
|--------|-----------|------|
| Capture | 2s @ device rate | Mic -> netwerk thread |
| Playback | 2s @ device rate | Netwerk thread -> speaker |

Lock-free SPSC (Single Producer Single Consumer) ring buffers scheiden de audio callback thread van de tokio netwerk thread.

### Capture processing (client TX)

1. cpal/Oboe callback vangt audio op van microfoon
2. Multi-kanaal -> mono (eerste kanaal)
3. Push naar capture ring buffer
4. Netwerk loop (20ms tick): pop naar accumulatiebuffer
5. Verwerk complete frames: TX gain -> (Yaesu: EQ) -> resample -> (Yaesu: compressor) -> AGC (optioneel) -> begrenzer op -1 dB -> Opus wideband 16kHz encode -> verzenden
6. Onvolledige frames blijven in accumulatiebuffer voor volgende tick

**Belangrijk:** De accumulatiebuffer voorkomt sample verlies. Eerdere implementatie met `pop_slice` op een grote buffer verloor het restant na elke frame, wat brokkelige audio veroorzaakte.

### Server RX (TCI -> client)

1. TCI RX_AUDIO_STREAM binnenkomst (48kHz PCM float32)
2. Resample 48kHz -> 8kHz
3. Opus narrowband encode
4. UDP send als Audio packet (0x01) naar alle verbonden clients

### Server TX (client -> TCI)

1. UDP Audio packet ontvangen -> push naar jitter buffer
2. Playout timer (elke 20ms): trek 1 frame uit jitter buffer
3. Opus wideband 16kHz decode
4. Resample 16kHz -> 48kHz
5. Stuur via TCI TX_AUDIO_STREAM naar Thetis

### Client RX playout

1. UDP Audio packets ontvangen -> push naar jitter buffer
2. Playout timer (elke 20ms): trek 1 frame uit jitter buffer
3. Opus narrowband 8kHz decode
4. Resample 8kHz -> device rate
5. Push naar playback ring buffer
6. Audio callback leest uit playback ring buffer

### RX1/RX2 Audio

De server stuurt RX1 en RX2 als aparte packet types (`Audio` 0x01 en `AudioRx2` 0x0E). De client decodeert en mixt ze:
- RX1 audio -> links of mono
- RX2 audio -> rechts of mono

### Yaesu Audio

Yaesu RX audio wordt als apart packet type (`AudioYaesu` 0x16) verstuurd. De server captureert van de Yaesu USB Audio CODEC en encodeert met Opus narrowband 8kHz. TX audio voor de Yaesu gebruikt Opus wideband 16kHz.

### TX Automatic Gain Control (AGC)

Schakelbare client-side AGC in het TX audiopad. Signaalpad:

```
Mic capture -> TX gain -> (Yaesu: EQ) -> resample 16kHz -> (Yaesu: compressor) -> [AGC] -> begrenzer -1 dB -> Opus wideband encode
```

Sinds 2.13.1 is de TX gain de eerste stap en komt de AGC erna; met de AGC aan zet de schuif het niveau dus niet meer, want de AGC trekt het gelijk. Stel de gain in met de AGC (en bij een Yaesu de compressor) uit. De begrenzer is de laatste stap vóór de encoder.

Peak-based envelope follower met noise gate:

| Parameter | Waarde | Beschrijving |
|-----------|--------|-------------|
| Target | -12 dB (0.25) | Gewenst piekniveau na AGC |
| Max gain | +20 dB (10x) | Maximale versterking |
| Min gain | -20 dB (0.1x) | Minimale versterking |
| Attack | 0.3 | Snel reageren op luide pieken |
| Release | 0.01 | Langzaam terugkeren naar hogere gain |
| Noise gate | -60 dB (0.001) | Geen gain boost bij stilte |

### Jitter Buffer Reset bij Device Switch

Bij wisseling van audio device (microfoon of speaker) worden alle jitter buffers gereset om frame-ophoping te voorkomen. Zonder reset kan de buffer oplopen tot 38+ frames (~760ms vertraging).

### RX Volume Synchronisatie

De RX Volume (RX1 AF Gain) is bidirectioneel gesynchroniseerd tussen Thetis en alle clients via TCI:

1. **Server -> Client:** Thetis pusht `volume:dB;` (of `rx_volume:0,0,dB;` voor stock .14+) → server forwardt als ControlPacket → client update
2. **Client -> Server:** Slider-wijziging → ControlPacket(Rx1AfGain) → server stuurt `rx_volume:0,0,dB;` over TCI

**Sync protocol:** Client stuurt pas volume naar server nadat de eerste waarde van de server is ontvangen (`rx_volume_synced` flag). Dit voorkomt dat de client zijn lokale waarde naar Thetis pusht bij connect.

---

## 15. Externe apparaten aan de server

Dit hoofdstuk gaat over de apparaten die op de **server** zijn aangesloten: de server praat ermee en stuurt hun toestand naar elke client. Wat op een client wordt aangesloten (een bedieningspaneel, MIDI, een morsepaddle, een Bluetooth-PTT-knop) hoort niet bij dit hoofdstuk.

ThetisLink heeft 7 wire-protocol `DeviceType`-waarden (0x01..0x07). Status wordt door de server uitgelezen en doorgestuurd naar alle verbonden clients. Elk apparaat kan individueel worden in-/uitgeschakeld in de server settings. De `Rotor`-waarde (0x06) dekt drie verschillende rotor-backends die mutex-exclusief geselecteerd worden via `rotor_backend` in de server-config.

### DeviceType enum

| Waarde | Apparaat | Verbinding |
|--------|----------|-----------|
| 0x01 | Amplitec 6/2 Antenneschakelaar | Serieel USB-TTL, 19200 baud |
| 0x02 | JC-4s / JC-3s Antenna Tuner (tot 6 parallel) | Adafruit MCP2221A USB-HID |
| 0x03 | SPE Expert 1.3K-FA Eindversterker | Serieel USB, 115200 baud |
| 0x04 | RF2K-S Eindversterker | TCP/IP |
| 0x05 | UltraBeam RCU-06 Antennecontroller | Serieel USB, 19200 baud |
| 0x06 | Rotor (3 backends, één tegelijk actief): EA7HG Visual Rotor / PstRotator (XML/UDP) / Yaesu G-1000DXC (MCP2221A, v2.1.0+) | UDP / UDP-XML / USB-HID afhankelijk van backend |
| 0x07 | RemoteServer | Intern (geen externe hardware: server-side reboot/shutdown control) |

> **Niet in deze tabel: de morsepeddel.** Die hangt aan de desktopclient en niet
> aan de server, en heeft daarom geen apparaat-ID in dit protocol. De client leest
> de MCP2221A zelf en stuurt sleutelflanken als `CwEdges`-pakketten; zie de
> Gebruikershandleiding, sectie "Morsesleutel: peddel op een MCP2221A".

### COM-poorten terugvinden na een hernummering (Windows, v2.14.2)

Windows houdt het COM-nummer van een apparaat alleen vast als het dat apparaat herkent. Een apparaat zonder eigen serienummer herkent het aan de USB-aansluiting, dus een kabel in een andere poort kan het een ander nummer geven. Daarom bewaart de server naast elke gekozen COM-poort wat het apparaat is (`sdr-remote-server/src/usb_identity.rs`), in de instelling `port_ids` van `thetislink-server.conf`:

```
port_ids=COM5=0403:6010:if=1,COM7=0403:6001:sn=A1B2C3D4
```

Per poort: vendor-id en product-id (hex), `if=` voor de interface van een samengesteld apparaat of het kanaal van een dubbele FTDI, en `sn=` voor het serienummer, alleen als het apparaat een echt eigen serienummer heeft. De lijst wordt afgeleid bij het opslaan van de instellingen en nooit getypt; voor een poort die op dat moment niet aanwezig is, blijft de vorige identiteit staan. Het geldt voor de vijf COM-poorten van de conf: radio 1, radio 2, Amplitec, SPE Expert en UltraBeam.

Bij de start van de server met de instellingen-GUI zoekt de server elke opgeslagen poort die er niet is, of waar nu een ander apparaat op zit, op onder zijn identiteit:

- **Eén kandidaat:** genomen, gemeld in de log en teruggeschreven in de conf.
- **Meer dan één** (twee gelijke apparaten zonder serienummer): niet geraden; een waarschuwing in de log vraagt de poort opnieuw te kiezen.
- **Geen:** de poort blijft zoals hij was; zit er een ander apparaat op, dan meldt de log dat.

Een verhuizing naar een naam die een andere poort daarna ook zou krijgen, wordt niet genomen. Twee poorten die van nummer wisselden, worden wel allebei genomen. Op Linux draait dit niet: daar is de naam onder `/dev/serial/by-id/` al zo'n identiteit.

### Amplitec 6/2 Antenneschakelaar

6-poorts coax switch met twee onafhankelijke schakelaars (A en B).

**Verbinding:** zoals elk serieel apparaat op de server (Amplitec, UltraBeam, SPE Expert) loopt hij via `serial_link`: de werkdraad opent de poort zelf, opent hem opnieuw als de verbinding weg is, en probeert elke 5 s zolang de poort ontbreekt, ook als het apparaat uit staat bij het starten van de server. Eén waarschuwing per onderbreking, één regel als de poort weer open is maar het apparaat nog niet antwoordt, één regel als hij terug is.

**ThetisLink protocol:**
- **Status:** switch_a = positie A (1-6), switch_b = positie B (1-6), labels = CSV met positie-namen
- **Commands:** SetSwitchA (0x01, value=positie 1-6), SetSwitchB (0x02, value=positie 1-6)

### JC-4s / JC-3s Antenna Tuners (MCP2221A USB-HID bridge)

Vanaf v2.0.3 worden StockCorner JC-4s / JC-3s tuners (inmiddels tot zes) parallel aangestuurd via een **Adafruit MCP2221A USB-naar-HID breakout** per tuner (vervangt het serial-RTS/CTS-flow uit v2.0.2). Het protocol is identiek voor JC-4s en JC-3s; het model-label is cosmetisch.

**Hardware (per tuner):**
- GP2 (digital out) → serie-gate-weerstand → transistor (2N7000 / MMBT3904) → grey "start"-draad naar GND.
- GP1 (ADC) → midpunt 1 MΩ + 1 MΩ 1:1 spanningsdeler op de yellow "tune-status"-draad (tune-actief ≈ 0 V; in rust rond 5 V na het inschakelen en duidelijk lager na een tune die echt getuned heeft, tot de tuner zijn voeding verliest: rond 3,3 V bij een gemeten JC-4s, het niveau hangt af van de tuner en de bedrading).
- Volledige wiring-schema's met componentwaardes en BJT/MOSFET-varianten: zie de interne MCP2221A-JC4s wiring reference (beschikbaar op aanvraag bij PA3GHM).

**Native library:** `mcp2221-hal` v0.1.0: vendored als `vendor/mcp2221-hal/`, dual-licensed `MIT OR Apache-2.0`; ThetisLink kiest de MIT-tak (Apache-2.0 ↔ GPL-2.0-only incompatible). Zie `NOTICE.md` en `compliance/THIRD-PARTY-LICENSES.html` voor attributie.

**Tune aan/uit** gaat naar Thetis via TCI `tune:0,true;` / `tune:0,false;` (doorgestuurd via een tokio channel). Met een Yaesu op Amplitec-poort B (v2.15.0) wordt een tuner op de antenne van B in plaats daarvan door die Yaesu getuned, op zijn eigen draaggolf (`amplitec_b`, `yaesu/tune_carrier`).

**Tune-volgorde:** staat de gele draad vóór de druk al onder de actieve rand (de tuner staat uit, bijna 0 V, of is bezig), dan doet de server niets en meldt hij Timeout. Anders gaat de eindtrap naar Standby; GP2 gaat hoog (de startknop) en blijft hoog tot de gele draad zakt (de ACK van de tuner) **én** de druk `min_press_ms` heeft geduurd (direct na het inschakelen wil een JC-Control een druk van ongeveer een kwart seconde); dan gaat de draaggolf aan en wacht de server tot de gele draad weer stijgt. Een stijging eerder dan `min_tune_ms` na de druk telt niet als einde. Na de stijging komt de draad 300 ms tot rust: op of boven `tuned_below_v` heeft de tuner niet getuned en wordt de toestand Timeout, eronder DoneOk. De draaggolf gaat uit en de eindtrap terug naar Operate, in beide gevallen. De serverlog toont per tune het niveau vóór de druk, het moment van loslaten en het niveau in rust.

**Tuner states:**

| State | Waarde | Beschrijving | Kleur in UI |
|-------|--------|-------------|------------|
| Idle | 0 | Geen tune actief | Grijs |
| Tuning | 1 | Tune bezig | Blauw |
| DoneOk | 2 | Tune succesvol | Groen |
| Timeout | 3 | Geen ACK binnen 3s, geen complete binnen 30s, niet getuned (de gele draad kwam tot rust op of boven `tuned_below_v`), of niet klaar (de draad al laag vóór de druk) | Amber (3s, dan Idle) |
| Aborted | 4 | Gebruiker afgebroken | Amber (3s, dan Idle) |

State `5` (DoneAssumed) bestond in v2.0.2 voor de assume-tuned compensatie en is in v2.0.3 verwijderd; oude clients die nog state 5 verwachten zien dit nooit meer van een v2.0.3 server.

**Per-tuner config keys** (in `thetislink-server.conf`):
- `tuner<N>_enabled`: slot aan/uit (N = 1 tot en met 6)
- `tuner<N>_model`: `jc-4s` / `jc-3s` (cosmetisch label)
- `tuner<N>_mcp_serial`: USB-serienummer van het toegewezen MCP2221A bord
- `tuner<N>_amplitec_pos`: Amplitec-A positie (1..6) waarachter de tuner fysiek hangt
- `tuner<N>_threshold_v`: switch-niveau op de gele draad (default 2.25 V)
- `tuner<N>_hysteresis_v`: dood-band rond de threshold (default 0.50 V)
- `tuner<N>_min_press_ms`: minimale druk op de startknop, gerekend vanaf de druk, nooit los vóór de ACK (default 400 ms, 0 tot 2000; 0 = los op de ACK)
- `tuner<N>_min_tune_ms`: hoe lang na de druk een stijging van de gele draad als einde van de tune mag tellen (default 0, tot 10000); het stelt uit, het beoordeelt niet
- `tuner<N>_tuned_below_v`: de gele draad moet na een tune onder dit niveau tot rust komen om als getuned te tellen (default 4,5 V, 0 tot 6,0; 0 = geen controle). Bij DoneOk zet een niveau op of erboven (de tuner is uit en weer aan gezet) de toestand terug naar Idle
- `mcp2221_section_expanded`: open/dicht-stand van het status-paneel MCP-blok

**Live toestand en instellingen vanaf een client (v2.14.2).** Het tunerpakket (`EquipmentStatus` met `DeviceType` 0x02) draagt in `switch_a` de tunertoestand, in `switch_b` of er voor de actieve antenne een tuner is, en in `labels` elke tuner met zijn gele draad en zijn vijf instellingen (`sdr_remote_core::tuner_settings`). Tuners staan gescheiden door `|`, de velden van één tuner door `;`, in deze volgorde:

```
slot;label;verbonden;geel_V;drempel;hysterese;min_druk;min_tune;getuned_onder;actieve_rand;rust_rand;geklemd
```

`slot` is het slot in de conf (vanaf 0), `label` de naam (het serienummer van de MCP2221A, zonder de twee scheidingstekens), `verbonden` en `geklemd` zijn 0 of 1, en `geel_V` is leeg zonder meting. De twee randen zijn de niveaus in volt waarmee de bridge elke meting vergelijkt; `geklemd` zegt dat ze zijn bijgesteld omdat de combinatie van drempel en hysterese nooit zou schakelen. Een tuner met minder dan twaalf velden wordt overgeslagen, en velden na het twaalfde leest een client niet. Een oudere client leest de `labels` van de tuner niet.

Een client zet één instelling met een `EquipmentCommand` `CMD_TUNE_SET = 0x03`, naast `CMD_TUNE_START = 0x01` en `CMD_TUNE_ABORT = 0x02`. De data is 6 bytes: slot (u8), instelling (u8), waarde (f32, big-endian). De instelling noemt haar eigen tuner (het slot), niet die op de actieve antenne. De server klemt de waarde op haar bereik en zet hem op de bridge en in de conf, zodat hij geldt voor de volgende tune en een herstart overleeft. Een data van een andere lengte, een onbekende instelling of een slot zonder tuner wordt gelogd en verder genegeerd.

| Nr | Instelling | Bereik | Stap | Conf-sleutel |
|----|-----------|--------|------|--------------|
| 1 | drempel | 0,5 tot 4,5 V | 0,01 V | `tuner<N>_threshold_v` |
| 2 | hysterese | 0,1 tot 2,0 V | 0,01 V | `tuner<N>_hysteresis_v` |
| 3 | minimale druk | 0 tot 2000 ms | 10 ms | `tuner<N>_min_press_ms` |
| 4 | minimale tunetijd | 0 tot 10000 ms | 100 ms | `tuner<N>_min_tune_ms` |
| 5 | getuned onder | 0 tot 6,0 V (0 = geen controle) | 0,05 V | `tuner<N>_tuned_below_v` |

De twee in ms worden op hele milliseconden afgerond.

Legacy v2.0.2 keys (`tuner_assume_tuned`, `tuner{1,2}_assume_tuned`, `threshold_ratio`, `baseline_override`) worden stilzwijgend genegeerd bij inlezen: bestaande config-files breken niet.

**PA bescherming:** tijdens tuning wordt SPE Expert of RF2K-S automatisch in Standby gezet en na tune hersteld naar Operate.

**Stale detectie:** DoneOk wordt grijs als de VFO-frequentie meer dan 25 kHz is verschoven t.o.v. de laatst succesvolle tune (per-tuner-slot bijgehouden zodat een tweede tuner niet de freq van de eerste meekrijgt).

**USB auto-reconnect:** de tuner-thread retry't elke 5 s zolang de bridge disconnected is; bij succes reset de timer. Geen exponential back-off.

### SPE Expert 1.3K-FA Eindversterker

Lineaire eindversterker, 1300W.

**Verbinding:** zoals elk serieel apparaat op de server (Amplitec, UltraBeam, SPE Expert) loopt hij via `serial_link`: de werkdraad opent de poort zelf, opent hem opnieuw als de verbinding weg is, en probeert elke 5 s zolang de poort ontbreekt, ook als het apparaat uit staat bij het starten van de server. Eén waarschuwing per onderbreking, één regel als de poort weer open is maar het apparaat nog niet antwoordt, één regel als hij terug is. Hij wordt alleen opnieuw geopend bij een harde I/O-fout (de poort verloren); een eindtrap die uit staat maar aan de USB hangt, geeft alleen time-outs en houdt zijn poort, want het openen kan RTS bewegen en een RTS-puls zet de eindtrap aan.

**Hardware protocol:** Eigen binair protocol met `0xAA 0xAA` preamble + command byte + data + XOR checksum.

| Command | Byte | Beschrijving |
|---------|------|-------------|
| Status query | 0x00 | Volledige status |
| Operate | 0x01 | Operate modus |
| Standby | 0x02 | Standby |
| Tune | 0x03 | Start tune cyclus |
| Antenna | 0x04 | Wissel antenne |
| Input | 0x05 | Wissel input |
| Power level | 0x06 | L/M/H |
| Band up/down | 0x07/0x08 | Band schakelen |
| Power on/off | 0x09/0x0A | Aan/uit |

**Status:** band, antenne, input, power level, forward/reflected power, SWR, temperatuur, spanning, stroom, alarm/warning flags, ATU bypass.

**UI:** Power bar met peak-hold en automatische schaal (L=500W, M=1000W, H=1500W), telemetrie, optioneel protocol log.

### RF2K-S Eindversterker

RF2K-S (RFKIT) solid-state eindversterker.

**Verbinding:** TCP/IP (bijv. `192.168.1.3:8080`).

**Status:** band, frequentie, temperatuur, spanning, stroom, forward/reflected power, SWR, error state, antenne type/nummer, tuner mode/setup, max power, device name.

**Commands:** rf2k_operate(bool), rf2k_tune, rf2k_ant1..4/ext, rf2k_error_reset, rf2k_close, rf2k_drive_up/down, rf2k_tuner (mode/bypass/reset/store/L/C/K bediening).

**UI:** Band en frequentie display, forward/reflected power met SWR, temperatuur, spanning, stroom, antenna selectie (4 + ext), ingebouwde tuner bediening, error status met reset knop.

### UltraBeam RCU-06 Antennecontroller

Controller voor UltraBeam stuurbare Yagi-antenne. Bestuurt elementlengtes via stappenmotoren over een lange (typisch 50 m) kabel naar de mast. De RCU-06 zelf houdt de motorposities bij via encoders op die kabel; ThetisLink relayt enkel gebruikerscommando's en leest status terug.

**Verbinding:** zoals elk serieel apparaat op de server (Amplitec, UltraBeam, SPE Expert) loopt hij via `serial_link`: de werkdraad opent de poort zelf, opent hem opnieuw als de verbinding weg is, en probeert elke 5 s zolang de poort ontbreekt, ook als het apparaat uit staat bij het starten van de server. Eén waarschuwing per onderbreking, één regel als de poort weer open is maar het apparaat nog niet antwoordt, één regel als hij terug is. Hij opent ook opnieuw na zes polls achter elkaar zonder antwoord (ongeveer 15 s).

**Hardware protocol:** Eigen framed binair protocol over RS-232 (USB-serieel, 19200 baud). Frame-format: `STX` (0xF5) + DLE-gequoot (`SEQ`, `COM`, `DAT…`, `CHK`) + `ETX` (0xFA). DLE-byte is `0xF6`. Checksum init `0x55`, per byte `chk = (chk ^ b) + 1` over `SEQ + COM + DAT…`; verificatie ontvangst is "berekening over `SEQ + COM + DAT… + CHK` moet 1 zijn".

| Command | ID | Beschrijving |
|---------|----|----|
| Status query | 1 | Band, richting, per-motor moving bitfield, controller-state, frequentie |
| Retract | 2 | Trek alle elementen in (transportstand) |
| Set frequency | 3 | kHz + richting (normaal / 180° / bidirectioneel) |
| Read elements | 9 | Element-posities in mm (6 × u16) |
| Motor progress | 10 | Afgelegde afstand (mm) + completion (0..60), één gedeelde waarde voor beide motoren |
| Modify element | 12 | Handmatig één element-lengte instellen |

**Status-respons (14 bytes DAT), per-motor bitfield (v2.0.0):**

| Byte | Veld | Opmerkingen |
|------|------|-------------|
| 0 | fw_major | Firmware major (bv. 0x42 = 66) |
| 1 | fw_minor | Firmware minor (bv. 0x04 = 4) |
| 2 | operation | 0=normaal, 2=user_adj, 3=setup |
| 3-4 | frequency_khz | LE u16, kHz |
| 5 | band | 0=6m … 10=160m |
| 6 | direction | 0=normaal, 1=180°, 2=bidir |
| 7 | flags | bit 0 = "any motor moving" / busy-flag |
| 8 | controller_state | Interne state-byte (typisch 0x22 / 0x23); geen motion-info |
| **9** | **motors_moving** | **Per-motor bitfield: bit 0 = motor 1, bit 1 = motor 2.** 0x00 = idle, 0x01 = alleen M1 beweegt, 0x02 = alleen M2, 0x03 = beide. |
| 10 | freq_max_mhz | Maximum frequentie (MHz) |
| 11-13 | trailing / reserved | Genegeerd door ThetisLink |

Pre-v2.0.0 las de parser byte 8 als `motors_moving`, die byte is in werkelijkheid een controller-state-waarde die zelfs in idle non-zero is, waardoor de motor-progress-poll continu vuurde en de per-motor weergave betekenisloos was. Vanaf v2.0.0 leest de parser byte 9 (gevalideerd door byte-transities te volgen tijdens een 40m → 20m band-switch en een retract-operatie: de bit die langer aan blijft staan correspondeert met de motor met de grootste element-positie-delta).

**Motor-progress (CMD 10) is één gecombineerde waarde** voor beide motoren. De RCU-06-firmware deelt geen voortgang per motor. ThetisLink toont twee M1 / M2 status-indicatoren (gestuurd door de byte-9 bitfield) plus één gedeelde voortgangsbalk.

**Unsolicited broadcasts:** Ongeveer elke 84-148 seconden stuurt de RCU-06 een 3-burst sequence van ongevraagde frames met dezelfde DAT als een CMD_STATUS-respons maar met `COM = 0x00` en een checksum die een andere init/algoritme gebruikt: `read_packet` rapporteert die als "Checksum mismatch (got 129)". De poll-loop herstelt zich automatisch binnen ~30 seconden. Gelogd op debug-niveau. Geen functionele impact (motorposities worden door de RCU-06 zelf bijgehouden, onafhankelijk van onze PC-verbinding).

**UI:** Frequentie/band display, richtingsindicator (forward/reverse), per-motor M1 + M2 indicatoren, gedeelde motor-progress-balk, elementlengtes per element, retract-knop.

### EA7HG Visual Rotor

Rotor controller voor draaibare antennes. Arduino Mega 2560 met W5100 LAN module.

**Verbinding:** UDP naar een door de gebruiker ingesteld `host:poort` (geen vaste default; bv. `192.168.1.4:3010`). Gebaseerd op het Prosistel-protocol.

**Commando's:**

| Commando | Beschrijving |
|----------|-------------|
| `AA?` + CR | Positie query. Antwoord: `STX A,?,<hoek>,<status> CR` |
| `AAG<nnn>` + CR | GoTo hoek (nnn = 000-360 graden) |
| `AAG999` + CR | Noodstop |

**Belangrijk:** Geen STX (0x02) prefix bij versturen. De response van de Arduino bevat wel STX.

**Status:** `R` = Ready (stilstand), `B` = Busy (draait).

**Polling:** Elke 200ms. Offline na 3 seconden zonder response.

**ThetisLink protocol:**
- **Status labels:** `angle_x10,rotating,target_x10` (hoek in tienden van graden, 0-3600)
- **Commands:** CMD_ROTOR_GOTO (0x01, data=angle_x10 LE u16), CMD_ROTOR_STOP (0x02), CMD_ROTOR_CW (0x03), CMD_ROTOR_CCW (0x04)

**UI:** Klikbare kompas-cirkel met groene naald (huidige positie), gele lijn (doelpositie), N/E/S/W labels met 30-graden tick marks, STOP knop, GoTo tekstveld.

---

## 16. Spectrum/Waterfall

### TCI IQ Modus

In TCI modus ontvangt de server IQ data via de TCI WebSocket (`IQ_STREAM`). De server verwerkt complex float32 I/Q pairs via de FFT pipeline.

```
TCI IQ_STREAM (receiver 0 of 1) → Complex float32 I/Q pairs → Accumulatie
→ Blackman-Harris window → Complex FFT forward (rustfft)
→ FFT-shift (DC naar centrum)
→ |c|^2 normalisatie (/ N^2)
→ dB schaal → 0-255 mapping (-150 dB → 0, -30 dB → 255)
→ EMA smoothing (alpha=0.4)
→ Per-client extract_view(zoom, pan) → max 32768 bins
→ Rate limit (fps per client)
→ SpectrumPacket → clients
```

### TCI IQ Stream

Spectrum data komt via de TCI WebSocket IQ stream.

- **Bron:** TCI `IQ_STREAM` commando, receiver 0 (RX1) en receiver 1 (RX2)
- **Sample formaat:** Float32 I/Q paren
- **Sample rate:** zie "DDC sample rate per RX" hieronder
- **Consumer:** Dedicated tokio task draineert IQ channels naar de spectrum processor

### DDC sample rate per RX

De IQ sample rate is per ontvanger configureerbaar via de **DDC sample rate dropdown** in de client (Spectrum-panel).

| Sample rate | Stock v2.10.3.15 | PA3GHM fork | Opmerkingen |
|-------------|------------------|---------------------|-------------|
| 48 kHz | ja | ja | minimaal IQ-venster, laagste CPU/netwerk |
| 96 kHz | ja | ja | |
| 192 kHz | ja | ja | |
| 384 kHz | ja | ja | default |
| 768 kHz | nee | ja | vereist `tci_caps_ex` + `ddc_sample_rate_ex` |
| 1536 kHz | nee | ja | maximum, vereist fork |

- **Stock TCI** (`IQ_SAMPLERATE`): de rate is globaal per Thetis-instance. Instellen voor RX1 beïnvloedt ook RX2; de client-dropdown clipt naar de globale waarde.
- **Fork TCI `_ex`** (`ddc_sample_rate_ex:<rx>,<rate>;`): rate is onafhankelijk selecteerbaar per RX0 en RX1. De server stuurt een push-update (`ddc_sample_rate_ex:<rx>,<rate>;`) zodat andere clients de wijziging live zien.
- **Netwerk-impact**: Float32 I/Q op 1536 kHz is ~12 MB/s raw. Opus op het audio-pad wordt niet beïnvloed; alleen de IQ-stream schaalt met de rate. ThetisLink streamt IQ van het server-procesgeheugen naar de spectrum processor van de client: er gaat geen IQ over UDP naar de client; alleen `SpectrumPacket` (binned + smoothed) gaat over de lijn.
- **FFT-grootte**: `ddc_fft_size()` schaalt mee met de sample rate; de bins/pixel-ratio blijft constant over alle rates.

### FFT Configuratie

Dynamische FFT grootte op basis van sample rate (`ddc_fft_size()` in `lib.rs`):

```rust
pub fn ddc_fft_size(sample_rate_hz: u32) -> usize {
    let target = (sample_rate_hz as usize) * 8 / 25;
    target.next_power_of_two().max(4096)
}
```

87.5% overlap (hop = FFT size / 8) voor Thetis-kwaliteit frequentieresolutie.

**Instelbare FFT size (client -> server):**

| FFT size | Hz/bin @384kHz | FFT/sec | Data window |
|----------|---------------|---------|-------------|
| 32768 | 11.7 | ~94 | 85ms |
| 65536 | 5.9 | ~47 | 171ms |
| 131072 (auto) | 2.9 | ~23 | 341ms |
| 262144 | 1.5 | ~12 | 683ms |
| 524288 | 0.7 | ~6 | 1365ms |

De desktoprij biedt de groottes van 32K tot en met `MAX_FFT_SIZE_K` aan die hooguit vier keer de sample rate zijn, en
de server klemt elke vraag op die grens; Auto (0) volgt `ddc_fft_size()`. De grootte is er één per ontvanger, gedeeld
door elke client: een client stuurt hem alleen met dat spectrum open (bij het openen, als de grootte gekozen wordt,
bij een nieuwe sessie en bij terugkomen van een Yaesu naar Thetis), en een VRX-spectrum, dat uit de FFT van zijn ontvanger gesneden wordt, stuurt de grootte van zijn ontvanger één keer
per opening. Op Auto (0) stuurt een client niets bij een opening of een nieuwe sessie; Auto kiezen met het spectrum open stuurt 0. Een zoomstap stuurt er geen.

### Server-Side Zoom/Pan

Elke client heeft eigen zoom/pan state op de server. De smoothed buffer wordt eenmalig per FFT frame berekend; per client wordt een view geextraheerd:

- **extract_view(zoom, pan, max_bins)**: selecteert visible bins, decimeert naar max 32768
- **Float stride**: `stride = visible as f64 / max_bins as f64`, dekt volledige zichtbare range af
- **Max-per-group**: behoud signaalpieken bij decimatie
- **center_freq_hz + span_hz**: per-view frequentie metadata in Hz-precisie

### Frequency Tracking

- Server ontvangt VFO frequentie via TCI push (`vfo:0,0,freq;`)
- `center_freq_hz` in SpectrumPacket = Hz-precisie
- DDS center freq uit TCI `dds:0,freq;`
- Band change detectie: buffer reset bij sprong > sample_rate/4

### VFO Marker Stabiliteit

- Client `pending_freq` tracking voorkomt VFO marker bounce bij tuning
- `pending_freq` wordt gewist zodra de server precies die frequentie meldt (na minstens 200 ms), of na 1 s
- Tijdens pending: de VFO-marker volgt de gevraagde frequentie zonder afvlakking

### Desktop Client Rendering

- **Spectrum plot** (150px): cyan spectrumlijn, max-per-pixel aggregatie (bins -> pixels)
- **Waterfall** (150px): scrollende textuur met ring buffer, contrast instelling
- **VFO marker**: rode verticale lijn, stabiel bij tuning (pending_freq pinning)
- **Filter passband**: grijze achtergrond + gele randlijnen, signed Hz offsets
- **Band markers**: alleen zichtbaar als band binnen display bereik
- **Band highlight**: memory-knoppen kleuren blauw bij actieve band
- **Dynamische freq-as**: tick spacing past zich aan aan zoom niveau
- **Scroll-to-tune**: scroll wheel in spectrum of waterfall = +/- 1 kHz
- **Drag-to-tune**: klik en sleep in spectrum = VFO volgt muis (100 Hz snap)
- **Click-to-tune**: enkele klik op spectrum -> VFO verplaatst (1 kHz snap)
- **Zoom/Pan sliders**: server-side zoom (1x-1024x), pan met 100ms debounce
- **Ref level (-90..0 dB) / range (20..130 dB) sliders**: instelbaar display bereik
- **Waterfall contrast slider**: power curve aanpassing
- **Colormap**: zwart -> blauw -> cyan -> geel -> rood -> wit (5-punt lineair)

### TX Spectrum Auto-Override

Bij PTT overschrijft de server automatisch de spectrum weergave:
- **TX:** Ref level -30 dBm, range 100 dB (120 dB met PA actief)
- **RX:** Gebruikersinstellingen hersteld

### Android Client

- **SpectrumPlot**: Compose Canvas, 120dp hoog
- **WaterfallView**: Bitmap ring buffer, 100dp hoog
- **FPS**: 5 fps standaard (bespaart 4G bandbreedte)
- **Toggle**: Button in MainScreen
- **Click-to-tune**: tik op spectrum -> VFO verplaatst

### Test Spectrum Generator

Zonder IQ data genereert de server gesimuleerde spectrum:
- DDC test: signalen rond VFO (+/- 10 kHz, +/- 30 kHz, +/- 50 kHz, +/- 65 kHz) + noise floor
- Beschikbaar voor UI-ontwikkeling zonder hardware

---

## 17. RX2/VFO-B Support

### Overzicht

ThetisLink biedt volledige ondersteuning voor de tweede ontvanger (RX2), op een radio die er een heeft. Dit omvat onafhankelijke audio, spectrum/waterfall, en alle bedieningselementen.

### Audio

In TCI modus ontvangt de server RX2 audio via `RX_AUDIO_STREAM` met receiver=1. De server encodeert dit apart en stuurt als `AudioRx2` (0x0E) naar clients die RX2 hebben ingeschakeld.

### Spectrum

RX2 spectrum wordt verwerkt in een onafhankelijke `Rx2SpectrumProcessor`, identiek aan de RX1 pipeline maar met eigen state:
- IQ data uit TCI `IQ_STREAM` receiver=1
- Eigen zoom/pan/fps per client
- Eigen smoothed buffer en FFT pipeline

### Per-client RX2 spectrum state

| Setting | Bereik | Default |
|---------|--------|---------|
| rx2_spectrum_enabled | bool | false |
| rx2_spectrum_fps | 5-30 | 10 |
| rx2_spectrum_zoom | 1.0-1024.0 | 1.0 |
| rx2_spectrum_pan | -0.5 tot 0.5 | 0.0 |

### RX2 TCI Commando's

| TCI commando | Functie | Bereik |
|--------------|---------|--------|
| `vfo:0,1,Hz;` | VFO-B frequentie | u64 Hz |
| `modulation:1,mode;` | RX2 mode | LSB/USB/CW/AM/FM/DIGU/DIGL/SAM |
| `rx_volume:1,0,dB;` | RX2 AF volume | -60..0 dB (0..100% in UI) |
| `rx_filter_band:1,low,high;` | RX2 filter low/high cut | Signed Hz |
| `rx_nr_enable_ex:1,enabled,level;` | RX2 NR level | 0-4 (0=uit, 1-4=NR1-NR4) |
| `rx_anf_enable:1,bool;` | RX2 ANF | true/false |
| `MeterPacket` push | RX2 S-meter | dBm via binary push |

### Desktop Client: Joined/Split Popout Windows

Twee weergavemodi:

**Split modus:** Bij klikken op "Pop-out" openen twee aparte vensters (RX1 + RX2).

**Joined modus:** Na klikken op "Join" worden beide vensters samengevoegd:

```
┌──────────────────────────────────────────────────────────┐
│  VFO-A controls          │  [Join]  VFO-B controls       │
│  14.345.000 Hz  S9+10    │  7.073.000 Hz  S7             │
│  [LSB] [USB] [AM] [FM]   │  [LSB] [USB] [AM] [FM]       │
├──────────────────────────────────────────────────────────┤
│  ═══════════════════ RX1 Spectrum ═══════════════════    │
│  ═══════════════════ RX2 Spectrum ═══════════════════    │
└──────────────────────────────────────────────────────────┘
```

### VFO Sync / Swap

- **VfoSync** (ControlId 0x14): VFO-B volgt automatisch VFO-A frequentie
- **VfoSwap** (ControlId 0x19): wisselt VFO A en B frequenties (maps to TCI `vfo_swap_ex;`)

### Diversity

Volledige diversity ondersteuning met controls voor enable, referentiebron (RX1/RX2), source (RX1+RX2/RX1/RX2), gain per receiver (3 decimalen), en fase-aanpassing. Interactieve cirkelplot (desktop + Android) toont real-time phase/gain vector.

**Smart Auto-Null** (Thetis-side, ~9 seconden):
1. Equalize: diversity uit, RX1/RX2 meters apart, gain automatisch instellen
2. Coarse sweep: 450° (360°+90° overlap) AVG sweep in configureerbare stappen
3. Fine phase: ±15° rond coarse null in 1° stappen
4. Gain optimalisatie: ±6dB rond equalized gain in 0.5dB stappen
5. Vergelijking: diversity off/on met resultaat in dB

Parameters configureerbaar via `diversity-smart.txt` (A-lijn):
`A coarseStep coarseSettle fineRange fineStep fineSettle gainRange gainStep gainSettle`

Tijdens de sweep broadcast Thetis real-time `diversity_phase_ex` en `diversity_gain_ex` naar alle TCI clients, waardoor de cirkelplot live meedraait.

---

## 18. Multi-channel Audio (v0.6.5)

Vervangt de afzonderlijke Audio (0x01), AudioRx2 (0x0E) en AudioBinR (0x1A) packets door een enkel **AudioMultiCh (0x1B)** packet dat per-channel mono Opus frames bundelt. Elk kanaal wordt onafhankelijk gecodeerd en meegezonden in hetzelfde UDP packet.

### Channel IDs

| ID | Kanaal | Codec | Sample rate | Aanwezig wanneer |
|----|--------|-------|-------------|------------------|
| 0 | RX1 | Opus narrowband | 8 kHz | Altijd (Thetis RX) |
| 1 | BinR | Opus narrowband | 8 kHz | Binaural aan (RX1 right channel) |
| 2 | RX2 | Opus narrowband | 8 kHz | RX2 ingeschakeld |
| 3 | Yaesu RX | Opus narrowband | 8 kHz | Yaesu radio (FT-991A / FTX-1) aangesloten |

CH3 (Yaesu) wordt toegevoegd wanneer een Yaesu radio (FT-991A of FTX-1) via USB serial + USB Audio CODEC is aangesloten. Het Yaesu RX-pad draait parallel aan het Thetis RX-pad; de client mixt CH0 (of CH1/2) en CH3 volgens de audio-routing-instellingen van de gebruiker. Bij Yaesu PTT capturet de server van de client-mic naar Yaesu CH3 TX (Opus wideband 16 kHz, zie §26) en routeert Thetis RX weg van de speaker voor de duur van TX.

### Voordelen

- **Zero L/R desync:** Binaural links en rechts zitten in hetzelfde packet met identieke sequence/timestamp. Geen jitter verschil tussen kanalen.
- **Atomaire levering:** Alle kanalen van hetzelfde tijdstip komen samen aan of gaan samen verloren.
- **Per-client filtering:** Server stuurt alle kanalen; client pakt alleen wat nodig is. Android ontvangt standaard alleen CH0 (RX1) om bandbreedte te besparen.
- **Backward compatible:** Oude Audio/AudioRx2 packets worden nog steeds geaccepteerd als fallback.

### Packet formaat

Zie sectie 5 (UDP Protocol), AudioMultiCh (0x1B).

---

## 19. Audio Routing: Mono/BIN/Split (v0.6.5)

Client-side audio routing via de **Audio** dropdown (desktop) of settings (Android). Bepaalt hoe de ontvangen kanalen naar de speaker worden gemixt.

### Modi

| Modus | Gedrag | Vereiste kanalen |
|-------|--------|------------------|
| **Mono** | RX1 mono naar beide oren. RX2 mono naar beide oren (mix). | CH0 (+CH2 als RX2 aan) |
| **BIN** | RX1-L linkeroor, BinR rechteroor (binaural). RX2 mono naar beide oren. | CH0, CH1, (+CH2) |
| **Split** | RX1 linkeroor, RX2 rechteroor. | CH0, CH2 |

### BIN modus en TX

Binaural wordt automatisch uitgeschakeld tijdens TX. Dit is een workaround voor een Thetis side-effect: BIN aan tijdens TX veroorzaakt audio-artefacten. De server schakelt `rx_bin_enable` uit bij PTT-on en herstelt bij PTT-off. Voor de gebruiker is dit transparant.

### ControlId

`AudioMode` (0x62): waarde 0=Mono, 1=BIN, 2=Split. Client-side only, wordt niet naar server gestuurd.

---

## 20. FEC Recovery (v0.6.5)

Verbeterde verloren-frame reconstructie via Opus Forward Error Correction in de jitter buffer.

### Mechanisme

1. Jitter buffer detecteert een ontbrekend frame (sequence gap)
2. **Peek-ahead:** buffer kijkt of het volgende frame al beschikbaar is
3. Als het volgende frame beschikbaar is: `decode_fec()` op dat frame met `fec=true` reconstrueert het ontbrekende frame uit de ingebedde FEC data
4. Als niet beschikbaar: standaard PLC (Packet Loss Concealment) via `decode(None)`

### Eigenschappen

- Transparante verbetering: geen extra bandbreedte, FEC data zit al in het Opus frame (ingesteld via `set_inband_fec(true)` en `set_packet_loss_perc(...)`)
- Effectief bij gespreid verlies (1-2 frames kwijt, volgende intact)
- Niet effectief bij burst loss (meerdere opeenvolgende frames kwijt)

### Sinds v2.9.0

Deze paragraaf beschreef het model van v0.6.5 en dat is op drie punten
achterhaald:

- **Foutcorrectie staat niet vast op 10%.** De server meet het verlies en zet de
  correctie aan en uit: "error correction on at N%" en "link clean again;
  error correction off". Dat verklaart ook waarom een fout in dit pad kan komen
  en gaan met de kwaliteit van de verbinding.
- **Elke stroom kiest zijn eigen formaat, en dat is niet meer weglaatbaar.**
  Decoder, herbemonsteraar en de breedbandvlag horen bij één type per stroom
  (`RxStream`). Verhulling en foutcorrectie liepen tot 2.9.0 altijd door de
  smalbandige decoder, ongeacht wat er binnenkwam.
- **Een gat is de codec, en niets dat erbij gemaakt wordt.** Opus extrapoleert
  uit het signaal van de stroom zelf, en daarom klinkt een wegval als je eigen
  ontvanger. Op bandruis dooft hij niet uit (over vier seconden gemeten houdt hij
  het niveau) dus er hoeft niets bovenop. (2.9.0 maakte er kort wel ruis bij;
  2.9.1 heeft dat weggehaald. De 260 ms fade die daarvoor werd aangehaald geldt
  voor spraak.)
- **Verhulling volgt het abonnement.** Een kanaal dat de operator heeft uitgezet
  wordt niet verhuld, en bij uitzetten vergeet die decoder zijn geschiedenis: op
  alle zes de stromen, de twee radioplekken erbij. Bij een herverbinding worden
  ook alle zes gewist; tot 2.9.1 gebeurde dat alleen bij de drie Thetis-stromen.
- **Een gat vroeg in een luistersessie is stil.** De codec moet eerst een tijd
  gedecodeerd hebben voordat er iets is om uit te extrapoleren, en de twee
  formaten zijn aparte decoders: omschakelen begint de andere vanaf niets.
  **De twee doen er niet even lang over.** Smalband draagt de band binnen enkele
  seconden alweer; breedband heeft veel langer nodig. Daardoor geeft dezelfde
  proef op hetzelfde kanaal een ander antwoord, afhankelijk van welk formaat er
  loopt. Op het gehoor gemeten door een radiostroom tegen RX1 te zetten en alleen
  het formaat te wisselen.
- **Bandlabels zijn ruimer dan de toewijzing van welk land dan ook.**
  `band_label` en `freq_to_band` benoemen een frequentie en sleutelen
  voorkeuren per band; ze bepalen niets dat de lucht in gaat, dus een
  gekanaliseerde band als 60m is in zijn geheel gedekt (5.250-5.450 MHz) in
  plaats van per regio. `dxcluster::freq_to_band` op de server is een aparte
  functie met dezelfde naam die DX-spots filtert: houd die twee gelijk.
- **Na acht seconden stopt de verhulling.** Ze is er om een hapering te
  overbruggen, niet om een verbinding te vervangen die weg is.


---

## 21. Audio Recording en Playback (v0.6.6)

WAV recorder voor RX audio in de client, met playback naar speaker of TX.

### Recording

- Per audiobron: **RX1**, **RX2**, **Yaesu 1**, **Yaesu 2**, **VRX1**, **VRX2** (v2.4.0), elk een eigen checkbox in de Server tab, alleen zichtbaar als die bron beschikbaar/ingeschakeld is
- Formaat: WAV, 16-bit mono (PCM). De sample-rate volgt de gedecodeerde stream-rate: meestal **8 kHz** (smalband) of **16 kHz** (breedband), dus meelopend met de RX-bandbreedte-instelling; hij wordt vastgelegd bij de eerste write van elk bestand
- Bestandsnaam: automatisch met timestamp, bijv. `rx1_2026-04-05_14-30-00.wav`
- Opname start/stop via checkboxes in de client GUI
- PCM na Opus decode, voor resampling naar device rate. Thetis en VRX zoals gedecodeerd; een Yaesu met de ontvangstcorrectie die de luidspreker en de meter ook krijgen (`yaesu_rx_correction`, niet het volume), sinds 2.13.1; van een server die de versterking zelf toepast (2.14.2) zit die al in het geluid en voegt de client niets toe

### Playback

Twee modi:

| Modus | Beschrijving | PTT |
|-------|-------------|-----|
| **Speaker** | Speelt WAV af via de lokale speaker. Geen netwerk, geen PTT. | Niet nodig |
| **TX inject** | Injecteert WAV audio in de TX pipeline (vervangt microfoon). Alleen actief tijdens PTT. | Vereist |

Bij TX inject wordt de WAV data frame-voor-frame (20ms) in de TX audio stream gemengd, alsof het van de microfoon komt. Stopt automatisch aan einde van het bestand of bij PTT-off.

---

## 22. Ultra Diversity Auto-Null (v0.6.6)

Alternatief voor Smart Auto-Null: een continu sweep-algoritme dat nauwkeuriger is door compensatie van AVG meter-lag.

### Algoritme

1. **Forward sweep**: 0° tot 450° in 1° stappen, continu (geen per-step settle), leest AVG S-meter bij elke stap
2. **Backward sweep**: 450° terug naar 0° in 1° stappen, zelfde aanpak
3. **True null**: gemiddelde van forward en backward minimum-fase. Dit compenseert de AVG meter lag: forward meet "te laat" (na het echte minimum), backward meet "te vroeg", het gemiddelde is het werkelijke minimum.
4. **Gain optimalisatie**: sweep gain rond de equalized waarde bij de gevonden null-fase
5. **Vergelijking**: diversity off vs. on, resultaat in dB verschil

### Verschil met Smart Auto-Null

| | Smart Auto-Null | Ultra Auto-Null |
|-|-----------------|-----------------|
| Stappen | Coarse (configureerbaar) + fine (1°) | 1° over volledige range |
| Settle | Per-stap settle time | Geen settle, continu |
| Richting | Alleen forward | Forward + backward |
| Nauwkeurigheid | Afhankelijk van settle tuning | Compenseert AVG lag automatisch |
| Locatie | Thetis-side | Server-side |

---

## 23. Spectrum Kleuren (v0.6.7)

Level-afhankelijke spectrum kleuren die overeenkomen met de waterfall colormap.

### Kleurverloop

Spectrum lijn en waterfall gebruiken dezelfde normalisatie en hetzelfde kleurverloop:

| Niveau | Kleur |
|--------|-------|
| Laag (noise floor) | Blauw |
| Onder gemiddeld | Cyaan |
| Gemiddeld | Geel |
| Hoog (signaal) | Rood |
| Zeer hoog (sterk signaal) | Wit |

### Normalisatie

Elke bin wordt genormaliseerd met dezelfde `ref_db` en `range_db` parameters als de waterfall:

```
t = clamp((bin_db - ref_db + range_db) / range_db, 0.0, 1.0)
```

Een `color_floor` van 0.25 zorgt ervoor dat de noise floor niet zwart is maar donkerblauw, voor betere zichtbaarheid.

### Platform-consistent

Desktop (egui) en Android (Compose Canvas) gebruiken identieke kleurberekening. De kleurmap is hardcoded (niet configureerbaar).

---

## 24. CAT-naar-TCI Vertaling (historisch, v0.6.7)

In v0.6.7 leerde de server intern ZZ-stijl CAT-commando's vertalen naar hun TCI-equivalent wanneer de auxiliaire CAT-verbinding niet beschikbaar was. **In v2.0.0 is het auxiliaire CAT-pad volledig verwijderd**, waardoor deze vertaal-laag runtime niet meer nodig is: elke interne aanroep is al een TCI-commando. De legacy mapping hieronder blijft nuttig voor gebruikers die externe CAT-clients aan de Thetis CAT-server (Thetis-zijde, niet ThetisLink-zijde) koppelen.

| Legacy CAT | TCI equivalent |
|------------|----------------|
| `ZZFA{freq}` | `vfo:0,0,{freq}` |
| `ZZFB{freq}` | `vfo:0,1,{freq}` |
| `ZZMD{mode}` | `modulation:0,0,{mode}` |
| `ZZME{mode}` | `modulation:0,1,{mode}` |
| `ZZTU{0/1}` | `tune:0,{true/false}` |
| `ZZTX{0/1}` | `trx:0,{true/false}` |

De v0.6.7 helper staat nog in source als `cat_to_tci()` (in `ptt.rs`) voor het enkele edge-geval waar een server-interne aanroep historisch een ZZ-string gebruikte; die voedt nu rechtstreeks de TCI-sender.

---

## 25. Remote Shutdown (v0.6.7)

Naast remote reboot (bestaand) is nu ook remote shutdown beschikbaar. Beide commando's gaan via EquipmentCommand packets.

### Commando's

| Commando | ID | Uitvoering | Delay |
|----------|-----|-----------|-------|
| Reboot | `CMD_SERVER_REBOOT` (0x01) | `shutdown /r /t 5 /f` | 5 seconden |
| Shutdown | `CMD_SERVER_SHUTDOWN` (0x02) | `shutdown /s /t 5 /f` | 5 seconden |

### UI

- **Desktop client:** knoppen in de Server tab (bevestigingsdialoog)
- **Android:** knoppen in het Settings menu (bevestigingsdialoog)

De server voert het commando uit op de Windows host waar de server draait. De `/f` flag forceert het sluiten van alle applicaties.

---

## 26. Yaesu FT-991A / FTX-1 Integratie

### Overzicht

De FT-991A wordt via USB serieel (CP210x) en USB Audio CODEC aangestuurd. De server communiceert via CAT ASCII-commando's (38400 baud, 8N1, hardware flow control RTS/CTS) op de Enhanced COM Port.

### Audio paden

| Pad | Richting | Codec | Sample rate | Bandbreedte |
|-----|----------|-------|-------------|-------------|
| Yaesu RX | 991A USB -> server -> client | Opus narrowband | 8 kHz | ~13 kbps |
| Yaesu TX | Client mic -> server -> 991A USB | Opus wideband | 16 kHz | ~24 kbps |

**FM -> DATA-FM transparantie (auto-DFM):** Bij Yaesu PTT schakelt de server automatisch van FM naar DATA-FM (nodig voor USB mic) en herstelt na PTT-off. De gebruiker ziet alleen FM in alle lijsten.

Gedetailleerde flow (PTT-toggle, server-gedreven). De server gebruikt **gecachte** Yaesu-status (gevoed door de 500 ms `IF;` poll-loop en incrementele updates). Hij leest geen actieve state op PTT-transities.

1. **PTT-on** (gecachte velden gelezen: `mode_char`, `auto_dfm_active`, `vfo_select` voor memory-mode-vlag, `memory_channel`):
   - Als `mode_char == '4'` (FM) **en** `auto_dfm_active == false`:
     - Stuur `MD0A;` (DATA-FM op de FT-991A: mode-digit `A`, **niet** `MD08;`).
     - Slaap 50 ms zodat de mode-change-transient van de radio settle't voordat TX aan gaat.
     - Zet gecached `auto_dfm_active = true` en `auto_dfm_saved_memory_channel` = `memory_channel` als momenteel in memory-mode (`vfo_select == 1`) en `memory_channel > 0`, anders 0.
     - Stuur `TX1;`.
   - Als al in DATA-FM (`auto_dfm_active == true` van een vorige toggle, of nooit in FM): stuur alleen `TX1;`, geen mode-change.
   - Als `mode_char == '4'` in memory-mode maar `memory_channel == 0`: een waarschuwing wordt gelogd ("state niet geïnitialiseerd") en MC-restore is niet mogelijk bij PTT-off. Vangt de IF-poll-init-transient (~100 ms na cold-boot) op waar het gecachte memory-kanaal nog niet is binnengekomen.
2. **TX**: Yaesu USB CODEC speelt client-mic audio af op 16 kHz Opus.
3. **PTT-off** (gecached veld gelezen: `auto_dfm_saved_memory_channel`):
   - Als `auto_dfm_active == true`:
     - Stuur `TX0;`.
     - Slaap 100 ms voor de TX-transition voordat mode-change komt.
     - Stuur `MD04;` om FM te herstellen.
     - Als `auto_dfm_saved_memory_channel > 0`: slaap 50 ms, stuur dan `MC<nnn>;` (zero-padded, bv. `MC012;`) om het opgeslagen memory-kanaal te recallen. De radio gaat terug in memory-mode met kanaalnaam, scan-state etc. behouden.
     - Wis gecached `auto_dfm_active = false` en `auto_dfm_saved_memory_channel = 0`.
   - Anders (radio was niet door ons auto-DFM'd): stuur `TX0;` en stop.
4. **Edge cases**:
   - Mode-change in memory-mode forceert de FT-991A uit memory-mode naar de VFO van dat kanaal: dit is onvermijdelijk om USB mic audio gerouteerd te krijgen. De MC-restore bij PTT-off herstelt memory-mode.
   - Als serial-reconnect plaatsvindt tijdens TX, wordt het gecachte memory-kanaal weggegooid. De gebruiker landt in DATA-FM/VFO en moet het memory-kanaal handmatig terugroepen.

De velden `auto_dfm_active: bool` en `auto_dfm_saved_memory_channel: u16` leven op de gecachte Yaesu-status struct (0 = geen opgeslagen kanaal).

### Ontvangstversterking op de server (v2.14.2)

De ontvangstversterking van elke Yaesu staat op de server en wordt daar toegepast, op het geluid van de radio vóór de squelch en de Opus-encoder (`sdr_remote_core::yaesu_rx_gain`, `sdr-remote-server/src/yaesu_rx_gain.rs`). De opname, de niveaumeter en de luidspreker van desktop en telefoon horen daardoor hetzelfde. Elke server heeft zijn eigen waarde, want het besturingssysteem bepaalt hoe luid de USB-geluidskaart van een radio levert.

Serverinstellingen (`thetislink-server.conf`):

- `yaesu_rx_gain_db` / `yaesu2_rx_gain_db`: de versterking van radio 1 en radio 2 in dB, van -12 tot +30 in stappen van 0,5. Leeg is de standaard van het model, uit de tabel die `yaesu_rx_levels_tuned` kiest: fabriek FT-991A +10 dB en FTX-1 +24,5 dB, ingesteld FT-991A +6 dB en FTX-1 +2 dB. Een waarde buiten het bereik wordt geklemd; NaN leest als leeg.

Het serverscherm zet de waarde met een schuif of met een niveauknop. De niveauknop luistert drie seconden naar wat de radio levert, vóór de versterking, en zet de versterking zo dat de pieken van een station op -10 dBFS komen. Hij neemt daarvoor niet het luidste frame van 20 ms, maar het frame op een tiende van boven. Onder -60 dBFS vindt hij geen station; komt er binnen zes seconden niet genoeg geluid, omdat niemand naar de radio luistert, dan vindt hij niets. In beide gevallen blijft de versterking staan. Een te hoge versterking klipt op volle schaal.

De server meldt dat hij de versterking toepast met bit 3 van byte 10 van `YaesuPresence` (0x2E); een client voegt dan geen eigen correctie toe.

### Memory Channel Editor

Leest/schrijft geheugenkanalen via het **MT commando** (Memory Tag):
- **Lezen:** `MT{nnn};` -> response met freq, mode, tone, shift + 12-char naam
- **Schrijven:** `MT{nnn}{freq}{clar}{mode}0{tone}{tonenum}{shift}0{TAG12};`
- **Recall:** `MC{nnn};` schakelt naar memory mode + selecteert kanaal
- Bij recall via ThetisLink blijft de radio in memory mode (scannen werkt)

Velden per kanaal: naam, RX freq, TX freq (berekend uit offset), mode, offset richting, offset freq, tone mode, CTCSS toon, AGC, NB, DNR, IPO, ATT, tuner, skip, step.

### EX Menu Editor (153 items)

Alle 153 setup menu-items zijn uitleesbaar en instelbaar via het **EX commando**:
- **Lezen:** `EX{nnn};` -> response `EX{nnn}{P2};`
- **Schrijven:** `EX{nnn}{P2};` met P2 in vaste veldlengte (1-8 digits)
- Enumeratie-items tonen een dropdown, numerieke items een tekstveld
- Gewijzigde waarden gemarkeerd met * (afwijking van default)
- Read-only items (RADIO ID) zijn grijs weergegeven
- **Waarschuwing:** menu 031-033 (CAT RATE/TOT/RTS) wijzigen kan de verbinding verbreken

### Radio Controls (Yaesu Popout Window)

| Control | CAT commando | Opmerkingen |
|---------|-------------|-------------|
| A/B (swap) | `SV;` | Wisselt VFO A <-> B frequenties |
| V/M | `VM;` | Toggle VFO <-> Memory mode |
| Mode (8 knoppen) | `MD0{x};` | LSB/USB/CW/CW-R/FM/AM/DIG-U/DIG-L |
| Band +/- | `BU0;`/`BD0;` | Band up/down (VFO-A) |
| Mem +/- | `MC{n};` | Stap naar het volgende/vorige **gevulde** memory-kanaal (slaat lege over); FT-991A dekt 1-117 (incl. PMS 100-117), FTX-1 gebruikt zijn eigen 5-cijferige vorm |
| A=B | `AB;` | Kopieer VFO A -> B |
| Split | `ST1;`/`ST0;` | Split mode toggle |
| Scan | `SC1;`/`SC0;` | Memory/VFO scan toggle |
| Tune | `AC002;`/`AC000;` | Tuner on/off |
| SQL | `SQ0{nnn};` | Squelch slider (0-255) |
| PWR | `PC{nnn};` (991A) / `PC{head}{nnn};` (FTX-1) | RF-vermogensslider, geklemd 5 W…max-per-band (`tx_power_max()` uit de EX max-vermogensmenu's) |
| MIC | `MG{nnn};` | Mic gain slider (0-100) |
| RF Gain | `RG0{nnn};` | RF gain slider (0-255) |

### VFO/Memory Status

Server pollt `IF;` elke 500ms. P7 veld geeft de modus:
- **VFO** (groen): normaal
- **VFO Split** (oranje): split mode actief
- **MEM nn naam freq** (blauw): memory mode met kanaalnaam

### Auto-reconnect

Bij stroomverlies van de 991A:
1. Serial thread detecteert 5s geen response -> status disconnected
2. Client toont "Power OFF"
3. Elke 3s probeert de server opnieuw te verbinden
4. Bij succes: serial + audio capture + output worden herbouwd
5. Persistente audio channels overleven reconnects (network loops hoeven niet te herstarten)

---

### CTCSS / DCS per geheugenkanaal (v2.7.0)

De toon*frequentie* zit niet in het geheugenrecord: `MT`/`MR` dragen wel de
tone-**mode**, maar hun P9-veld staat vast op `00`. De toon zelf is een
eigenschap van het kanaal waar de radio op dát moment op staat, en wordt gelezen
en geschreven met `CN` (`CN0` = CTCSS-nummer, `CN1` = DCS-code) plus `CT` voor de
mode.

Daarom is het uitlezen van de tonen van een hele geheugenlijst een expliciete
actie en geen onderdeel van de gewone uitlezing (`ControlId::YaesuReadMemoryTones
0x97`): de server moet de kanalen met een tone-mode langslopen, elk kanaal
terugroepen en bevestigen dat de radio er werkelijk naartoe is gesprongen vóór
hij de toon leest. Die wandeling

- **pauzeert een lopende scan** (`SC;` -> `SC0;`) en hervat hem in de stand waarin
  hij stond;
- **bevestigt elk kanaal** met de leesvorm van het model: `MC;` op de FT-991A,
  `MC0;` op de FTX-1, die het side-cijfer draagt (FTX-1 CAT OM 2508-C p.19). De
  verkeerde vorm sturen is een ongeldige vraag die de radio niet beantwoordt, en
  dan wordt elk kanaal overgeslagen;
- **maakt eerst de seriële invoerbuffer leeg**, omdat een restant van een
  voorafgaande bulk-uitlezing voor deze bevestigingen zou worden aangezien;
- **breekt af bij TX** en keert terug naar het kanaal waar de radio stond.

**Beperking FTX-1 (v2.8.0):** lezen werkt; een toon *opslaan* in een geheugenkanaal
niet, en de reden staat zwart op wit in plaats van dat hij is afgeleid: `MW` heeft
wel een veld voor de toon-**modus** (P8) maar geen voor het toon-**nummer** (P9 is
`00: (Fixed)`), en `MW` is set-only. Een geheugen schrijven zet de toon van dat kanaal
in de radio dus terug op 100,0 Hz. ThetisLink bewaart de tonen in zijn eigen lijst en
zet telkens de juiste terug zodra de radio op een kanaal landt, dus zenden via
ThetisLink werkt gewoon, maar de radio op zichzelf zendt op geschreven kanalen
100,0 Hz uit. Vanwege die prijs staat schrijven naar de FTX-1 uit tot het in de
serverinstellingen is geaccepteerd. Zie [Bekende Beperkingen](#32-bekende-beperkingen) voor het
volledige verhaal.

## 27. Netwerk Authenticatie (HMAC-SHA256 + TOTP 2FA)

### Challenge-Response

ThetisLink gebruikt wachtwoord-authenticatie via een pre-shared key (PSK) (verplicht: de server start niet zonder geldig wachtwoord, ook niet vanaf de opdrachtregel) met optionele TOTP twee-factor authenticatie:

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Server
    C->>S: Heartbeat (nieuw adres)
    S->>C: AuthChallenge(nonce) [16 byte random]
    C->>S: AuthResponse(HMAC, nonce_c) [HMAC-SHA256(wachtwoord, nonce), eigen 16-byte nonce erachter]
    S->>C: AuthResult(1, bewijs) [accepted, bewijs = HMAC(K, label‖nonce‖nonce_c), K = HKDF(wachtwoord, nonce‖nonce_c)]
    Note over C: Client leidt K af en controleert het bewijs,<br/>geen of verkeerd bewijs: geweigerd
    C->>S: Heartbeat (normaal verder)
```

Met TOTP 2FA ingeschakeld:

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Server
    C->>S: Heartbeat (nieuw adres)
    S->>C: AuthChallenge(nonce) [16 byte random]
    C->>S: AuthResponse(HMAC, nonce_c) [HMAC-SHA256(wachtwoord, nonce), eigen 16-byte nonce erachter]
    S->>C: AuthResult(2, bewijs) [totp_required, het bewijs komt bij deze stap]
    S->>C: TotpChallenge
    Note over C: Client toont TOTP invoerveld<br/>Heartbeats gepauzeerd
    C->>S: TotpResponse(code) [6-cijferige code]
    S->>C: AuthResult(1) [accepted, geen bewijs hier - dat kwam bij de wachtwoordstap]
    C->>S: Heartbeat (normaal verder)
```

De client stopt heartbeats tijdens het wachten op TOTP input. Dat houdt de sessie op de server niet in leven: een client bij de codestap is nog niet aangemeld. De server geeft hem twee minuten om te typen (sinds v2.13; daarvoor vijftien seconden). Een code die daarna komt krijgt geen antwoord; na vijf seconden laat de client die poging los, zijn heartbeats lopen weer, de server daagt hem opnieuw uit en hij vraagt een nieuwe code (een server van v2.13 of later; een oudere houdt de oude poging vast tot zijn termijn, en de client meldt dan na nog vijf seconden "geen antwoord"). Komt het antwoord laat in plaats van nooit, dan geldt het alsnog: de client bewaart de nonces van de poging tot een nieuwe uitdaging ze vervangt, en verbindt. Een client waarvan een heartbeat binnenkomt terwijl de server zijn codestap nog vasthoudt (een herstart, of hetzelfde adres via de relay) krijgt een nieuwe uitdaging zodra die codestap twee seconden oud is: daarvoor kan de heartbeat zijn eigen zijn, nog onderweg; wat de operator ondertussen aanraakt is geen klop.

### Eigenschappen

- **Wachtwoord verplicht**: de server start niet zonder geldig wachtwoord (min. 8 tekens, letters + cijfers), via de GUI, de autostart en de opdrachtregel; met 2FA aan ook niet zonder volledige sleutel
- **TOTP 2FA optioneel**: TOTP-SHA1, 6 cijfers, 30 seconden periode, +/-1 periode clock skew tolerantie
- **Geen overhead** op data packets (audio/spectrum): alleen IP:port check na auth
- **Brute-force bescherming**: 5 pogingen per client (IP:port), daarna 60s blokkade
- **Wachtwoord** gaat nooit over het netwerk (alleen HMAC van random nonce)
- **Obfuscated opslag** in config bestanden (XOR met vaste sleutel + hex encoding)
- **Constant-time vergelijking** ter voorkoming van timing side-channel attacks

### Implementatie Details

- Nonce: 16 bytes (`NONCE_SIZE`), gegenereerd met `rand::thread_rng()`
- HMAC output: 32 bytes (`HMAC_SIZE`), SHA-256
- TOTP: SHA-1, 6 digits, 30s period (RFC 6238 compatibel)
- TOTP secret: 20 bytes random, opgeslagen als base32
- TOTP URI: `otpauth://totp/ThetisLink?secret=BASE32&issuer=ThetisLink`
- QR code in server GUI voor eenvoudig scannen met authenticator app
- Obfuscatie sleutel: `ThetisLink-PSK-2026` (XOR per byte, niet cryptografisch)
- AuthResult codes: 0=rejected, 1=accepted, 2=totp_required

### Configuratie

**Server** (`thetislink-server.conf`, automatisch opgeslagen via GUI):
```
password=<obfuscated>
totp_enabled=true
totp_secret=<obfuscated>
```

**Client** (`thetislink-client.conf` of password veld):
```
password=<obfuscated>
```

**Android:** Settings dialog -> Server wachtwoord. TOTP code wordt bij verbinding gevraagd.

Wachtwoorden en TOTP secrets worden automatisch obfuscated bij opslaan.

---

## 28. Virtuele Ontvangers (VRX) (v2.2.0)

Twee onafhankelijke **virtuele ontvangers** (VRX1 op RX1/VFO-A en VRX2 op RX2/VFO-B) worden uit de wideband DDC-I/Q-stream gesneden door een FFT-channelizer (de nieuwe `vrx-rs`-crate). Elke VRX heeft zijn eigen luisterfrequentie, demod-mode, filter, high-resolution spectrum/waterfall, S-meter en audio, en wordt in de hoofd-RX-audio gemengd naast RX1/RX2 en de aangesloten Yaesu-radio's. State (enable/frequentie/mode/filter) blijft behouden over reconnects.

Voor de volledige geïllustreerde uitleg van de signaalketen (van radiogolf tot geluid) en van het server -> client netwerkpad, zie de publieke uitleg-pagina's:
- [Hoe een VRX werkt](https://cjenschede.github.io/ThetisLink/VRX-uitleg.html)
- [Het netwerkpad](https://cjenschede.github.io/ThetisLink/Netwerk-uitleg.html)

### FFT-channelizer-principe

De channelizer maakt van één wideband complex I/Q-stream een smalbandig audiokanaal op een instelbare draaggolf-offset, zonder per VRX een volledige spectrum-FFT te draaien:

```
Wideband DDC-I/Q (96 / 192 / 384 / 768 / 1536 kHz)
  -> accumuleren in FFT-frames -> voorwaartse FFT
  -> selecteer de bins rond de VRX-draaggolf-offset (bin-selectie)
  -> iFFT van de geselecteerde band -> demodulatie per mode
  -> 8 kHz (NB) of 16 kHz (WB) audio -> Opus-encode -> AudioVrx
```

De voorwaartse-FFT-kosten worden over de input-batch geamortiseerd; een VRX-kanaal toevoegen voegt alleen een per-kanaal iFFT + demod + Opus-encode toe, niet nóg een volledige spectrum-FFT. Dit is hetzelfde architectuur-patroon dat WebSDR / OpenWebRX op grotere schaal gebruiken.

### Bin-breedte en output-rates

- **62,5 Hz audio-bins.** De iFFT-grootte is zo gekozen dat de bin-breedte exact 62,5 Hz is bij beide output-rates: 128-punts iFFT bij 8 kHz (NB) en 256-punts iFFT bij 16 kHz (WB). De voorwaartse-FFT-grootte schaalt mee met de input-DDC-rate zodat FFT- en iFFT-bin-breedte gelijk zijn (`fft_n = ifft_n x input_rate / output_rate`). Filterranden worden gekwantiseerd naar veelvouden van 62,5 Hz zodat ze direct op bin-indices afbeelden.
- **NB-output (8 kHz, Opus narrowband)** is de default: SSB/CW, ~4 kHz audio-bandbreedte.
- **WB-output (16 kHz, Opus wideband)** wordt gekozen voor AM/FM-kwaliteit. WB wordt ook aangestuurd door de globale RX-bandbreedte-schakelaar (ControlId `ThetisWidebandAudio` 0x66, §5).

### Demodulatie-modes

`VrxMode` ondersteunt USB, LSB, AM, SAM en FM. SSB extraheert één zijband en geeft het reële deel; AM demoduleert via envelope; SAM coherent tegen de draaggolf, die een PLL volgt (sinds v2.3.0); FM geeft de fase-afgeleide tussen opeenvolgende complexe basisband-samples (`atan2` kwadrant-correct sinds de v2.2.0-fix).

### Protocol-oppervlak

- **Audio:** `AudioVrx` (0x21), `vrx_id` kiest VRX1/VRX2, NB of WB.
- **Afstemmen:** `FrequencyVrx` (0x22) zet de absolute luisterfrequentie; de server rekent dit om naar een bin-offset t.o.v. het live DDC-centrum. Per-DDC-bucket frequentie-geheugen houdt elke VRX op zijn plek wanneer je naar een band terugkeert.
- **High-res spectrum:** `SpectrumVrx1/2` (0x23/0x24), aan/uit en breedte via `VrxSpectrumEnable*` (0x71/0x72) + `VrxSpectrumSpanKhz*` (0x73/0x74).
- **Controls:** `VrxEnable*`, `VrxMode*`, `VrxVolume*`, `VrxFilterLow/High*` (0x67–0x70).

Alle VRX-audio en -spectrum is per client gegate (zie §5, *Per-client subscription-gating*), zodat oudere clients nooit een VRX-packet-type ontvangen.

---

## 29. Dual-radio: tweede Yaesu (slot 1) (v2.2.0)

Een tweede Yaesu-radio draait naast de eerste als een **onafhankelijk kanaal** (slot 1), elk met een eigen CAT-seriële poort, USB-audio-device, frequentie, mode, PTT en memory-set. Slot 0 is de bestaande radio (packets `0x16`–`0x19`, ongewijzigd); slot 1 gebruikt de additieve packet-varianten `0x25`–`0x29` en de gespiegelde controls `0x80`–`0x8F`.

### Model-autodetect via `ID;`

Het radiomodel wordt bij bring-up gedetecteerd uit de CAT `ID;`-respons (`RadioModel::from_id_code`):

| `ID;`-code | Model |
|------------|-------|
| `0670` | FT-991A |
| `0840` | FTX-1 |

De Yaesu-CAT-dialect is grotendeels gedeeld, dus `RadioModel` draagt alleen de paar per-model-verschillen (autodetect-code, audio-device-naam, mode-code-extra's en enkele commando-formaat-quirks: bv. de FTX-1 gebruikt 5-cijferige memory-kanalen `MC0{ch:05};` en een power-head-prefix `PC{head}{nnn};`, waar de 991A 3-cijferig `MC{ch:03};` en `PC{nnn};` gebruikt). Detectie probeert de seriële poort met een baud-fallback. Een bring-up-probe logt een waarschuwing als het gedetecteerde model niet matcht met de geconfigureerde slot (waarschijnlijk een USB-enumeration-swap). Een onbekende maar reagerende Yaesu-`ID` zet het slot-model standaard op **FTX-1** (`detect_model` → `unwrap_or(Ftx1)`), geparseerd met het gedeelde, 991A-compatibele CAT-dialect.

Twee identiek genoemde `USB Audio CODEC`-devices (één per radio) kunnen onderscheiden worden met een `#N`-index-suffix in de audio-device-selector.

### Per-radio packet-varianten en RadioInfo

Slot 1 heeft eigen audio (`AudioYaesu2` 0x25), state (`YaesuState2` 0x26), frequentie-set (`FrequencyYaesu2` 0x27) en memory-data (`YaesuMemoryData2` 0x28): elk byte-identiek in layout aan de slot-0-tegenhanger. De server broadcast ook `RadioInfo` (0x29) (`slot + model`) zodat een dual-radio-bewuste client elk paneel correct labelt ("991A 1" / "FTX1" enz.). Al het slot-1-verkeer is gegate achter `Yaesu2Enable` (default uit), zodat een onbewuste of oudere client het nooit ontvangt.

### FTX-1 software-squelch

De hardware-squelch van de FTX-1 gate't zijn USB-audio niet, dus een FM-kanaal zou continu ruis streamen. Een **server-side software-squelch** lost dit op:

- De fast-poll-loop voegt `RI0;` toe naast `SM0;` voor beide modellen: op de FTX-1 voor de `RI` P8-busy-vlag (hieronder) plus de P2 Hi-SWR-vlag, op de 991A alleen voor zijn `RI0` P2 Hi-SWR-vlag. Het `RI` P8-veld (FTX-1) rapporteert de busy-status van de radio -> `squelch_open`.
- Bij gesloten squelch faded de audio-loop de FTX-1 (Yaesu) USB-audio naar stilte (een korte gate-envelope, ~200 ms volledige fade) in plaats van abrupt af te kappen; alleen de fade-randen worden gelogd. Dit gate't alleen het USB-audiopad van de radio zelf: niet de VRX- of Thetis-audio.
- **Alleen FM-familie-modes.** Gating geldt voor internal mode 5 (FM / FM-N / DATA-FM). Op SSB/CW/AM/data is de busy-flag betekenisloos, dus audio gaat altijd door. `squelch_open` is default **true** (open), zodat een radio die niet software-squelch-gated is (de 991A) of elk kanaal vóór de eerste poll nooit gegate wordt.

De FTX-1 **WIRES-X** EX-menu-velden zijn toegevoegd aan de EX-editor (§26).

---

## 30. Relay (afstandsbediening over internet)

Een rechtstreekse QUIC-verbinding tussen client en server werkt op een LAN of achter
een port-forward. De relay bestaat voor al het andere: een client op mobiele data, een
station achter CGNAT, een netwerk dat inkomende verbindingen blokkeert. Beide kanten
melden zich **uitgaand** aan bij een rendez-vousserver; de relay koppelt ze en geeft
de QUIC-verbinding door.

Twee crates:

| Crate | Rol |
|---|---|
| `sdr-remote-relay` | Relay-**clientbibliotheek**, meegelinkt in zowel de desktop-/Android-client als de server. Bevat de transportlogica die hieronder beschreven staat. |
| `thetislink-relay` | De **rendez-vousbinary** op een VPS: forwarder, stationsregister (SQLite), beheerdersdashboard. |

### 30.1 Kamers, rollen en koppeling

Een relay-verbinding draagt een **stationsnaam** en een **rol** (`station` of
`client`). Peers met dezelfde stationsnaam delen een *kamer*: de server verbindt
als station, elke client van dat station als client.

- Eén stationsplek per kamer; een nieuwe stationsverbinding **verdringt** de vorige.
- Maximaal `MAX_CLIENTS = 8` clients per kamer. Het sentinel-schema hieronder zou er
  254 toelaten, maar een kleinere grens houdt de belasting per station laag zodat
  één VPS veel stations kan bedienen.
- Een client mag een **id per installatie** meesturen; opnieuw verbinden met
  hetzelfde id herneemt de bestaande plek in plaats van een tweede te bezetten.
  Zonder dat vult een haperende verbinding de kamer en wordt de volgende poging
  geweigerd ("room full").
- De relay pingt elke peer elke `KEEPALIVE_INTERVAL` (5 s) en ruimt hem op na
  `PEER_DEAD_TIMEOUT` (15 s) zonder frame of pong, zodat een half-open
  TCP-verbinding niet eeuwig een plek bezet houdt.
- Zolang zijn hello niet is aanvaard heeft een verbinding `HELLO_TIMEOUT` (10 s)
  voor de WebSocket-handdruk en daarna nog eens 10 s voor de hello, en er kunnen
  niet meer dan `MAX_PENDING_HELLOS` (64) verbindingen tegelijk in die fase zijn; de
  volgende wordt gesloten. De relay leest geen WebSocket-bericht of -frame groter
  dan `WS_MAX_MESSAGE` (256 KiB), voor de hello en erna; het grootste echte is een
  TLT1-frame met een volle u16 aan inhoud. Een hello met een stuurteken in de
  stationsnaam wordt geweigerd: de naam komt zoals hij binnenkwam in de logregels.

### 30.2 Eén QUIC-verbinding door de relay

Sinds v2.13 vervoert de relay geen ThetisLink-frames meer, maar de QUIC-verbinding
zelf. quinn draait op een eigen socket (de routelaag, `sdr-remote-quic/src/route.rs`):
een pakket voor de relay krijgt een TLU1-kop (`magic(4) | versie(1) | vlaggen(1) |
client_id(1) | seq(4 LE) | token(32)`), de relay stuurt de inhoud ongelezen door, en
de andere kant ontvangt `[client_id] + inhoud`. De relay heeft geen sleutel en kan de
verbinding niet lezen.

**Het wachtwoordbewijs zit vast aan de verbinding.** Beide kanten leiden uit de
TLS-sessie 32 bytes af (`Binding`), en de bewijzen van client en server (hoofdstuk 27)
worden daarover berekend. Het certificaat zelf wordt niet gecontroleerd: een
tussenpersoon houdt twee TLS-sessies met twee verschillende bindingen, en een bewijs
dat in geen van beide past.

### 30.3 Sentinel-adressen

De server adresseert clients met een `SocketAddr`. Elke QUIC-verbinding krijgt een
synthetisch adres in `198.51.100.0/24` (TEST-NET-2), zodat sessiebeheer,
abonnementen en verzendplekken niet hoeven te weten langs welke weg een client komt.
Daaronder ziet quinn elke relayclient op één vast adres per `client_id` in
`192.0.2.0/24` (TEST-NET-1): een quinn-server volgt een bekende verbinding pas na een
padcontrole naar een nieuw adres, en een quinn-client neemt alleen pakketten aan van
het adres waarmee hij verbond. Geen van deze bereiken is routeerbaar.

### 30.4 De grant, prikken en L+R

Na het aanmelden (wss) krijgt een kant een **grant**: het UDP-token en het UDP-adres
van de relay. De relay bindt het token aan de eerste bron die hij ziet, dus alle
datagrammen van één kant gaan uit één socket. Een nieuwe relaysessie (na een
netwerkwissel, met een nieuw token) krijgt een nieuwe socket en meteen een
keepalive.

Zodra de relay UDP van een kant ziet, meldt hij het openbare adres dat hij ziet
(`udp-seen`). **Pas na het wachtwoord** biedt de client dat adres aan (`PunchOffer`,
0x38) en antwoordt de server met het adres waarvandaan hij prikte (`PunchReady`,
0x39); beide sturen pakketten naar elkaar tot de rechtstreekse weg werkt. Daarna
loopt dezelfde QUIC-verbinding rechtstreeks (**D+R**); valt die weg stil, dan gaat ze
terug door de relay (**R**). Zijn beide openbare adressen gelijk (app en server achter
dezelfde router) dan geeft de server binnen de verbinding ook zijn thuisadres door, en
probeert de client dat op poort 4580 (**L+R**).

Met **Rechtstreeks verbinden toestaan** uit (`allow_direct=false`, alleen met een
ingestelde relay) neemt de server niemand op zijn eigen poort aan en prikt hij niet:
alles blijft R.

### 30.5 De TCP-uitwijkroute, een netwerkwissel en een andere versie

**De TCP-uitwijkroute.** Laat een netwerk geen UDP door, dan reist dezelfde
QUIC-verbinding over de wss-lijn met de relay, in TLT1-frames (`magic(4) | versie(1) |
client_id(1) | lengte(2 LE) | inhoud`). Zolang de client niet weet dat UDP werkt,
stuurt hij elk pakket beide kanten op; QUIC gooit het dubbele weg. Ziet de relay binnen
`UDP_SEEN_WAIT` (10 s) geen UDP, dan toont de app "This network lets no UDP through;
ThetisLink uses a fallback route over TCP (more delay)" en heet de weg **R (TCP)**. Op
TCP wacht alles achter een verloren pakket; daarom is dit een noodroute, en alleen als
R.

**Een netwerkwissel.** Op een nieuw standaardnetwerk beëindigt de relaybibliotheek de
lopende sessie en begint ze meteen een nieuwe op het nieuwe netwerk, met een korte
herhaalladder zolang dat netwerk nog opkomt. Op de telefoon geeft de app door wanneer het
nieuwe netwerk er is (`networkAvailable`), en dan breekt de bibliotheek de lopende wachttijd af. De gebruiker krijgt
daarvan geen melding; het staat in het log.

**Een andere versie aan de andere kant.** De peerberichten over wss (TLR2) dragen
`proto=quic`. Ontbreekt dat (een programma van vóór 2.13) dan zet de bibliotheek de
relaystatus op `Error` met "The other side runs an older version of ThetisLink (before
2.13): update it to this version". Een peerbericht draagt geen clientnummer: met
clients van beide versies in één kamer volgt de melding van het station wie het laatst
sprak.

### 30.6 De VPS-binary

`thetislink-relay` draait achter een TLS-proxy en levert:

- de **forwarder** (`main.rs`): kamers, plekken, keepalive, byte-totalen per peer
  die lock-vrij worden opgeteld en één keer bij verbreken worden weggeschreven,
  nooit een schrijfactie per frame;
- een **stationsregister** in SQLite (`store.rs`): `stations`, `devices`, `admin`,
  `station_usage`. Stationssleutels worden gehasht; beheerderswachtwoorden met
  Argon2id;
- een **beheerdersdashboard** (`admin_api.rs`) voor stations, apparaten, verbruik en
  quota per apparaat, en een back-up met één klik (`VACUUM INTO`). Inloggen gaat via
  sessies met CSRF-bescherming en een snelheidsbegrenzing per IP, alleen bereikbaar
  van achter de proxy.

De rondgangstijd en "peer online" die de relaystatus toont, komen uit de
peerberichten (TLR2) over wss.

---

## 31. Chat en diagnosepostbus (v2.9.0)

Een tweede dienst naast de relay, in een eigen container, met een eigen database
en een eigen route. De scheiding is een eis en geen voorkeur: een update van de chat
mag de relay nooit stilleggen, want die draagt audio en PTT.

### 31.1 Opzet

```
browser ─┐
         ├─ Caddy :443 ──┬─ /chat*  → thetislink-chat :18082 ─ chat.db
client  ─┤               ├─ /admin* → thetislink-relay :18081 ─ stations.db
server  ─┘               └─ /       → thetislink-relay :18080  (wss tunnel)
```

De afhankelijkheid wijst **chat → relay** en nooit andersom. De chat vraagt de
relay om een beheerderswachtwoord of sessie te valideren; de relay weet niets van
de chat en hoeft er niets voor te veranderen.

### 31.2 Het ticket

De relay ondertekent een kortlevend ticket (HMAC-SHA256, 15 minuten, vernieuwd na
de halve looptijd) en geeft het aan elke geregistreerde peer mee in het antwoord
`relay-ready`, naast het UDP-token. De chat controleert de handtekening voordat iets
in de payload een beslissing stuurt. Geen ticket betekent geen chat: dat is gewoon
een relay zonder chat erachter, en een normale toestand.

`THETISLINK_CHAT_KEYS` bevat de ondertekensleutels, gescheiden door komma's; de eerste
ondertekent en ze controleren allemaal, zodat een sleutel kan worden gewisseld zonder
een vaste omschakeldag.

### 31.3 Endpoints

| Methode | Pad | Wie |
|---|---|---|
| GET | `/chat/version` | iedereen: het enige endpoint zonder ticket |
| GET | `/chat/state` | ticket |
| POST | `/chat/consent`, `/chat/leave` | ticket |
| GET | `/chat/messages?since=` | ticket |
| POST | `/chat/read` | ticket, alleen een deelnemer (2.14.2) |
| POST | `/chat/message` | ticket + `chat:write` |
| POST | `/chat/message/edit` | ticket + `chat:write`: een eigen bericht, binnen 15 minuten |
| POST | `/chat/diagnosis` | ticket + `chat:write` + dagteller |
| GET | `/chat/replies` | ticket |
| POST | `/chat/reply/dismiss` | ticket, ook met een ban |
| GET/POST | `/chat/admin`, `/chat/admin/api/*` | beheerder |
| GET/POST | `/chat/admin/diagnoses`, `/diagnosis`, `/release`, `/reply` | beheerder |
| GET/POST | `/chat/admin/bans`, `/ban`, `/unban`, `/recent`, `/housekeeping`, `/prune-preview` | beheerder |

Een melding vraagt **geen toestemming**: meedoen aan de chat betekent instemmen met
een naam die anderen zien, terwijl een melding een privélijn naar de beheerder is.
Het eerste eisen voor het tweede zou een publieke identiteit afdwingen voor een
privébericht.

**Ongelezen berichten per station (2.14.2).** De chatdienst houdt per station bij tot
welk bericht het gelezen heeft, in de tabel `read_marks` (station, laatst gelezen id,
tijd). Daardoor is de teller "(N)" op de chatknop op elke client van een station
dezelfde. `unread` staat in het antwoord van `/chat/state` (alleen voor een deelnemer)
en van elke `/chat/messages`; het telt de berichten van anderen na de markering, niet
de eigen. Een station zonder markering krijgt er een op het nieuwste bericht, en begint
dus zonder ongelezen berichten. `POST /chat/read` met `{"id": N}` zet de markering op
bericht N, alleen vooruit en nooit voorbij het nieuwste bericht, en antwoordt met wat
nog ongelezen is. Wie geen deelnemer is, krijgt 403. Wie de chat verlaat, verliest zijn
markering.

Een client meldt een bericht als gelezen nadat het nieuwste bericht vijf seconden in
beeld stond (`READ_AFTER` in `sdr-remote-chat/src/model.rs`): op desktop en server met
het chatvenster open, in focus en niet naar de taakbalk weggezet, op de telefoon met het
chatscherm open en de app op de voorgrond. Een nieuwer bericht laat de vijf seconden
opnieuw beginnen.

Het relay-adres is op desktop en server een tekstveld dat live meeloopt. Een gewijzigd
adres neemt de chat pas over als het een seconde stilstaat (`RELAY_SETTLE`), zodat
typen geen verbinding start en geen ticket naar een half adres stuurt. Het adres bij
de start geldt meteen. Een ander relay-adres is een andere chatdienst: wat de chat van
de vorige wist, vervalt.

### 31.4 De beheerderskant

Twee ingangen, en die zijn voor verschillende aanroepers. Een **bearer token**
(`THETISLINK_CHAT_ADMIN_TOKEN`) voor een commandoregelclient, en een **sessiecookie**
voor de pagina op `/chat/admin`. De pagina ruilt eenmaal een wachtwoord in voor een
cookie (HttpOnly, Secure, SameSite=Strict, `Path=/chat/admin`, 30 minuten glijdende
inactiviteit) plus een CSRF-token dat nodig is bij alles wat iets verandert. Een bearer
token heeft geen CSRF nodig: een browser voegt er nooit uit zichzelf een toe.

Het wachtwoord dat de pagina accepteert is het beheerderswachtwoord van de **relay**:
één persoon beheert beide diensten, dus er is één ding om te onthouden. De chat stuurt
wat er getypt is door naar de eigen login van de relay en gelooft het antwoord; hij
bewaart het wachtwoord niet en de hash ook niet. Een relay die niet bereikbaar is geeft
503 en telt **niet** als mislukte poging (het zegt niets over het wachtwoord), terwijl
niet te controleren pogingen een eigen teller hebben, zodat het token tijdens een
storing niet vrij te raden is.

De pagina draagt een `Content-Security-Policy` met een nonce per antwoord op zijn twee
inline blokken, plus `nosniff` en `no-referrer`. Hij toont de log van iemand anders, en
dat is het enige op de pagina dat van buiten komt.

### 31.5 Grenzen

| | |
|---|---|
| bericht | 2000 tekens: houdt logfragmenten buiten een gedeelde ruimte |
| bewaartermijn | 90 dagen, of eerder bij 200 000 berichten |
| melding | 4 MB, 100 per station per dag |
| postbus | 200 MB totaal, niet opgehaalde meldingen vervallen na 30 dagen |
| verzoek | 8 MB bij Caddy, 8 MB in de lezer, 10 s van aannemen tot antwoord |
| verbindingen | 32 tegelijk in behandeling (`MAX_CONNECTIONS`); de volgende wordt gesloten |

De grens van de lezer moet boven de meldingsgrens blijven, en een toets zegt dat: bij
64 kB was dat niet zo, en een melding die langer was werd stil ingekort en daarna
geweigerd als ongeldige JSON.

### 31.6 Redactie

Twee mechanismen, en het verschil is het ontwerp:

- **de log krijgt een denylist**: relayhost, IP-adressen, e-mailadressen, gebruikersnamen
  in paden, alles wat op een sleutel lijkt. Niemand kan opsommen wat een logregel bevat,
  dus patronen zijn het enige wat er is. Loopback blijft bewust staan: `127.0.0.1` is
  geen persoon en zegt iets nuttigs.
- **de instellingen krijgen een allowlist**, per familie, met een absoluut veto op elke
  naam die `password`, `secret`, `token`, `key`, `url`, `instance`, `credential` of
  `auth` bevat. Het veto wordt eerst gecontroleerd en wint: elke gevoelige sleutel in
  beide configuratiebestanden past met zijn voorvoegsel op een veilige familie, dus
  zonder veto hadden de families alles meegestuurd.

Alles faalt dicht. Als de relayhost niet te bepalen is, wordt er niets gebouwd.
Roepnamen worden bewust **niet** verwijderd: ze kunnen iemands zelfgekozen naam zijn,
en ze maken een melding vaak pas leesbaar.

### 31.7 De log van de server ophalen vanaf een client (pakket 0x35/0x36)

`ServerReportRequest` (0x35, client → server, alleen header) vraagt de verbonden server
om zijn eigen bijlage. De server bouwt en schoont die op met dezelfde code die de client
voor zijn eigen bestanden gebruikt, en antwoordt dan met `ServerReportPart` (0x36):

```
header(4) | part u16 | parts u16 | len u16 | bytes
```

1100 bytes per deel, met een korte pauze na elke zestien. Er wordt niets bevestigd en
niets opnieuw verzonden; dankzij de nummering kan een client een volledige overdracht
onderscheiden van een met verlies, en "163 van 171 delen" zeggen in plaats van een
kortere log bij te voegen die er compleet uitziet. Een overdracht die stokt, verloopt
na 20 seconden.

Alleen een geauthenticeerde client kan het vragen (al het andere wordt ruim daarvoor
bij de auth-poort weggegooid), en dat is de bedoelde drempel: wie de zender kan
laten zenden, mag de log erover lezen.

De telefoon haalt de log van de server op dezelfde manier op als de desktop, via
dezelfde motor (`chat_request_server_report` en `chat_server_report` in
`sdr-remote-android/src/bridge.rs`; 2.14.2).

Een melding zegt sinds 2.14.2 wat ze van de andere kant bevat (`OtherSide` in
`sdr-remote-core/src/diagnose.rs`, gedeeld door desktop, serverscherm en telefoon).
Achter de eigen bijlage komt een van vijf afsluitende regels:

| Geval | Regel in de melding |
|---|---|
| de log van de server is aangekomen | `--- the server, on its own machine ---`, gevolgd door die log |
| gevraagd, maar niet compleet | `--- the server's log was requested but did not arrive (<have> of <parts> parts) ---` |
| de melder liet hem weg | `--- the server's log was left out by the reporter ---` |
| geen verbinding met een server | `--- not connected to a server: the server's log is not included ---` |
| verstuurd vanaf de server zelf | `--- sent from the server: no client's log is included ---` |

Tekst die is aangekomen telt, ook als de verbinding daarna wegviel. Draagt een melding
de log van de server niet, dan vraagt de client voor het versturen of dat zo moet; het
serverscherm zegt vooraf dat het geen log van een client meestuurt.

### 31.8 Uitrol

```
docker compose up -d --build thetislink-chat
docker builder prune -f
```

Alleen die container wordt aangeraakt. De tweede regel is geen netheid: zeven dagen
relaybuilds lieten ooit 2,84 GB buildcache achter, en een volle schijf betekent dat
Caddy geen certificaat kan vernieuwen: een relay die door een chatupdate plat gaat,
en dat is precies wat de scheiding moet voorkomen.

De chat staat achter het compose-profiel `chat`: de dienst bij naam noemen, zoals hier, start hem; een kale
`docker compose up` start hem alleen met `COMPOSE_PROFILES=chat` in `.env`.

---

## 32. Bekende Beperkingen

1. **HPSDR protocol-dekking:** ThetisLink praat met Thetis (via TCI), niet rechtstreeks met de SDR-hardware. Zowel HPSDR Protocol 1 (Hermes, Angelia, Orion) als Protocol 2 (ANAN 7000DLE, 8000DLE, G2, Hermes-Lite 2, etc.) worden daarom ondersteund zolang Thetis zelf het apparaat ondersteunt.

2. **Single TX:** Slechts een client tegelijk kan zenden. Andere clients ontvangen PttDenied.

3. **Yaesu EX menu items 031-033:** CAT RATE/TOT/RTS wijzigen via ThetisLink kan de seriele verbinding met de radio verbreken.

4. **macOS:** Experimentele ondersteuning. cpal werkt met CoreAudio maar sommige USB audio devices worden niet correct gedetecteerd.

5. **FTX-1 CTCSS/DCS schrijven:** de toon van een geheugenkanaal kan bij een FTX-1
   **niet over CAT worden opgeslagen**, en dat staat zwart op wit: het `MW`-commando
   heeft wel een veld voor de toon-**modus** (P8) maar geen veld voor het
   toon-**nummer** (P9 is `00: (Fixed)` in de FTX-1 CAT-handleiding) en `MW` is
   set-only, dus teruglezen kan ook niet. Een geheugen schrijven zet daarmee de
   **toon van dat kanaal in de radio terug op 100,0 Hz**, zonder CAT-commando om die
   te herstellen. Alle andere routes zijn gemeten en dicht: een toon die je vóór het
   opslaan zet wordt door het opslaan gewist, een toon die je erná zet verdwijnt bij
   de eerste kanaalwissel.

   **(v2.8.0)** ThetisLink werkt hier omheen in plaats van te doen alsof het er niet
   is. De tonen staan in de lijst van de server, en telkens als de radio op een
   geheugenkanaal landt zet de server de toon van dat kanaal opnieuw (`CT` + `CN`).
   Twee CAT-commando's per kanaalwissel, niets naar de bank geschreven, en zenden via
   ThetisLink werkt gewoon. De grens is eerlijk: dit geldt **alleen zolang ThetisLink
   verbonden is**. De radio zelf zendt uit wat er is opgeslagen, en dat is na een
   schrijfactie 100,0 Hz. Omdat een schrijfactie die tonen kost, staat het schrijven
   naar de FTX-1 **standaard uit**. *Write radio* geeft de lijst dan nog steeds aan de
   server (de tonen erin worden per kanaal gezet en werken dus) maar er gaat niets de
   radio in; wat je daarmee opgeeft is dat een gewijzigde frequentie of naam in de lijst
   van de server staat en niet in de set. Pas als de voorwaarde in de serverinstellingen
   is geaccepteerd (Yaesu → *Schrijven van FTX-1-geheugenkanalen toestaan*) wordt de
   radio zelf geschreven. Lezen is nooit gepoort. De FT-991A slaat tonen
   wel gewoon op en heeft hier geen last van.

6. **Een geheugenkanaal wissen:** kan bij geen van beide radio's over CAT: er bestaat
   geen commando voor. Schrijven kan wel, leegmaken niet, dus een ongewenst kanaal
   wis je op de set zelf. Een rij verwijderen in de clienttabel haalt hem alleen uit
   de lijst; in de radio blijft het kanaal staan.

7. **Oudere versies:** een programma van v2.12 of ouder komt niet tot een verbinding met een programma van v2.13, in geen van beide richtingen: v2.13 spreekt alleen QUIC, v2.12 geen QUIC. De oudere kant meldt "server niet bereikbaar". Werk server, desktop en app tegelijk bij. Ook een v2.13-client tegen een server die geen bewijs geeft, weigert die server (sectie 27).

8. **Gemengde versies op één station:** met clients van v2.12 en v2.13 in één relaykamer wisselt de relaystatus van het station tussen de versiemelding en groen, omdat een peerbericht geen clientnummer draagt (sectie 30.5).

9. **Relaymeldingen op de telefoon:** de app toont de relaystatus niet; de desktop toont hem op het verbindscherm, de server als zweeftekst in het statuspaneel.

10. **TUNE op een RX-only-antennepositie:** ThetisLink weigert een TUNE vanaf een client vooraf; hij bereikt de radiosoftware niet. Wat overblijft: een TUNE of MOX aan de radio-pc bij radiosoftware zonder eigen receive-only wordt pas achteraf gestopt. Een Yaesu op poort B wordt op een receive-only-positie geweigerd.
