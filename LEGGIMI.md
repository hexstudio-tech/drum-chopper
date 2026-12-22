# Drum Chopper — Sample Extractor

App desktop per estrarre campioni (kick, snare, hat…) da stem di batteria.

## Avvio

Fai **doppio clic su `Drum Chopper.exe`** (in questa cartella). Non va installato: è il programma completo.
Per averlo sul desktop: clic destro su `Drum Chopper.exe` → *Mostra altre opzioni* → *Invia a* → *Desktop (crea collegamento)*.

Se `Drum Chopper.exe` non c'è, fai doppio clic su **`AVVIA.bat`**: lo compila (qualche minuto la prima volta) e poi lo apre.

## Dopo aver modificato il programma, o per creare l'installer

Fai doppio clic su **`CREA-INSTALLER.bat`**. Ricompila il programma con le modifiche:
- aggiorna `Drum Chopper.exe` qui nella cartella;
- mette nella cartella `dist` l'installer (`Drum Chopper_0.1.0_x64-setup.exe`) con collegamento sul desktop.

Per compilare servono solo **Rust** e **Visual Studio Build Tools (C++)** (su questo PC ci sono già): non serve altro.
La prima volta lo script installa da solo anche `cargo-packager`, lo strumento che crea l'installer.
(Windows SmartScreen può avvisare "editore sconosciuto": clic su *Ulteriori informazioni → Esegui comunque*.)

### Linux e macOS

Serve **Rust** (https://rustup.rs). Su Linux servono anche le librerie di sviluppo ALSA
(Debian/Ubuntu: `sudo apt install libasound2-dev pkg-config`). Poi, in questa cartella:

```
cargo build --release
```

Il programma è `target/release/drum-chopper`: un unico file, senza altre dipendenze.
Su Linux, se è disponibile X11 (anche tramite XWayland, presente di serie su KDE e GNOME), il programma
lo usa al posto di Wayland: così funziona il trascinamento dei file e l'animazione resta a 60 fps.
Per forzare Wayland: `DC_WAYLAND=1 ./drum-chopper` (lì il trascinamento non funziona: usa l'icona cartella o Ctrl+O).

## Come si usa

| Azione | Come |
|---|---|
| Caricare un file | trascina un `.wav/.mp3/.flac` ovunque nella finestra, oppure icona cartella in alto (Ctrl+O) |
| Spostare il play cursor | clic/trascina sull'**overview** in alto, sul **righello** della waveform, o sulla linea del cursore. Funziona anche mentre suona |
| Nuova selezione | trascina sulla waveform grande (un semplice clic sposta solo il cursore) |
| Regolare START / END | trascina le linee o le linguette `START` (in alto) / `END` (in basso). Se sono fuori vista restano **agganciate al bordo in arancione** |
| Zoom / scorrere | rotella = zoom, Shift+rotella = scorri, Alt+trascina = sposta la vista, barretta sotto l'overview = sposta la vista, `SEL` / tasto Z = zoom sulla selezione |
| Play / Loop | Spazio / tasto L. Col LOOP acceso suona in loop tra START ed END **con i fade** (= esattamente ciò che verrà esportato). Col LOOP spento la riproduzione prosegue libera nella traccia, a meno che AUTO END sia acceso. Dopo aver fatto una nuova selezione, Spazio parte sempre da START. Quando disegni una selezione col mouse, START si aggancia da solo al primo colpo che c'è dentro (END si sposta di conseguenza); poi puoi ritoccarli a mano |
| Transienti | ← → (o PREV / NEXT): START va qualche ms prima del colpo. **SENS** = sensibilità, **PRE** = ms prima dell'attacco, **AUTO END** = il play si ferma a END (con i fade), e con PREV/NEXT l'END si mette da solo prima del colpo successivo |
| Fade | manopole FADE START / END (in ms): sfumatura visibile nella waveform e applicata all'audio |
| Volume | manopola VOLUME (dB): ascolto + export, nessuna normalizzazione. La waveform si allarga/restringe; in **rosso** ciò che supera 0 dB |
| EQ | clic sulle icone HIGH PASS / BELL / LOW PASS per accenderle (LED blu). Sullo schermo: trascina = frequenza (e dB per la Bell), rotella = SLOPE (HP/LP) o Q (Bell), doppio clic sulla Bell = 0 dB |
| Export | scrivi o incolla il percorso nel campo PATH (o usa l'icona cartella), scegli il nome, premi EXPORT (file .wav 24 bit, stesso sample rate dell'originale) o Ctrl+E. Non sovrascrive mai: se il file esiste crea `_2`, `_3`… Clic sulla riga di stato = apre la cartella. Il percorso resta salvato per la volta dopo |
| Manopole | trascina su/giù (Shift = fine), rotella, doppio clic = valore di default |

Lo spettro mostra l'audio in tempo reale mentre suona; da fermo mostra lo spettro della selezione **con EQ e volume già applicati**.

Le impostazioni (percorso, nome, EQ, fade…) vengono ricordate alla riapertura.

Da fermo il programma non ridisegna nulla e spegne il motore audio, quindi non consuma CPU.

## File del progetto

Il programma è scritto interamente in **Rust**; l'interfaccia è disegnata con **egui** (nessun browser incorporato).

- `src/main.rs` — avvio: finestra, icona, font
- `src/app.rs` — logica dell'interfaccia: stato, mouse, tastiera, file, export
- `src/ui/` — disegno: `layout.rs` (posizioni e ridimensionamento), `widgets.rs` (manopole, pulsanti, LED, moduli),
  `screens.rs` (overview, waveform, spettro/EQ, meter), `paint.rs` (gradienti, ombre, testo),
  `sprites.rs` (pulsanti, LED, manopole e riquadri disegnati una volta in piccole texture e riusati a ogni frame;
  `DC_NOSPRITES=1` disegna tutto a ogni frame, per confronto)
- `src/audio.rs` — motore audio in tempo reale (riproduzione, EQ, volume, fade) ed export
- `src/dsp.rs` — transienti, filtri, spettro, WAV · `src/decode.rs` — lettura wav/mp3/flac/aiff/ogg/m4a
- `src/files.rs`, `src/settings.rs` — cartelle, salvataggio, impostazioni
- `fonts/` — font liberi (licenza SIL OFL 1.1): **D-DIN** al posto di Bahnschrift, **Inconsolata** al posto di Consolas
- `assets/` — icone del programma
- `vendor/egui-wgpu/` — copia della libreria egui-wgpu 0.38.1 con una correzione di prestazioni per il driver
  Vulkan Intel su Linux (funzione `upload_size`); se si aggiorna egui va riallineata o tolta da `Cargo.toml`
- `esempi/test_drums.wav` — un loop di prova

Le impostazioni sono salvate in `%APPDATA%\drum-chopper\settings.json` (Windows),
`~/.config/drum-chopper/settings.json` (Linux), `~/Library/Application Support/drum-chopper/settings.json` (macOS).
