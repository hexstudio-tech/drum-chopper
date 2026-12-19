# Drum Chopper — Sample Extractor

App desktop per estrarre campioni (kick, snare, hat…) da stem di batteria.

## Avvio

Fai **doppio clic su `Drum Chopper.exe`** (in questa cartella). Non va installato: è il programma completo.
Per averlo sul desktop: clic destro su `Drum Chopper.exe` → *Mostra altre opzioni* → *Invia a* → *Desktop (crea collegamento)*.

Se `Drum Chopper.exe` non c'è, fai doppio clic su **`AVVIA.bat`**: lo compila (qualche minuto la prima volta) e poi lo apre.

## Dopo aver modificato l'interfaccia, o per creare l'installer

Fai doppio clic su **`CREA-INSTALLER.bat`**. Ricompila il programma con le modifiche:
- aggiorna `Drum Chopper.exe` qui nella cartella;
- mette nella cartella `dist` l'installer (`Drum Chopper_1.0.0_x64-setup.exe`) con collegamento sul desktop.

Per compilare servono **Rust** e **Visual Studio Build Tools (C++)** (su questo PC ci sono già) e **Node.js**.
(Windows SmartScreen può avvisare "editore sconosciuto": clic su *Ulteriori informazioni → Esegui comunque*.)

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

- `src-tauri/` — guscio desktop in **Rust (Tauri)**: finestra, cartelle, apertura file, salvataggio
- `renderer/js/bridge.js` — collega l'interfaccia ai comandi Rust
- `renderer/` — interfaccia: `index.html`, `style.css`, `js/` (manopole, DSP, motore audio, schermi, logica)
- `esempi/test_drums.wav` — un loop di prova
