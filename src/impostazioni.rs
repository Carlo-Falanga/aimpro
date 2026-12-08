//! Le parti del menu per mirino, bersagli e stanza, suoni. Solo fuori dal giro, come tutto egui.

use egui::{Color32, CornerRadius, RichText, Sense, Stroke, Ui};

use crate::aspetto::{ColoriBersaglio, ColoriStanza, Griglia, StanzaPersonale, Tema};
use crate::config::{Config, LIMITI_VOLUME};
use crate::mirino::{self, Forma, LIMITI_BORDO, LIMITI_LUNGHEZZA, LIMITI_SPAZIO, LIMITI_SPESSORE, Mirino};

fn colore32(c: [f32; 4]) -> Color32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(b(c[0]), b(c[1]), b(c[2]), b(c[3]))
}

fn colore3(c: [f32; 3]) -> Color32 {
    colore32([c[0], c[1], c[2], 1.0])
}

/// Alta quanto il mirino più grande (spazio, braccio e bordo al massimo da ogni lato) più un margine: nessun
/// valore del menu la taglia.
const ALTEZZA_ANTEPRIMA: f32 = 2.0 * (LIMITI_SPAZIO.1 + LIMITI_LUNGHEZZA.1 + LIMITI_BORDO.1) + 12.0;

/// L'anteprima del mirino sulla parete della stanza del tema scelto, con gli stessi pixel del giro
/// (`mirino::pezzi`).
fn anteprima(ui: &mut Ui, m: &Mirino, stanza: ColoriStanza) {
    let (area, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ALTEZZA_ANTEPRIMA), Sense::hover());
    let p = ui.painter_at(area);
    p.rect_filled(area, CornerRadius::same(8), colore3(stanza.pareti));
    // Le linee della griglia, come sulla parete del giro.
    let linee =
        colore3(stanza.linee).gamma_multiply(if stanza.griglia == Griglia::Nessuna { 0.0 } else { 0.6 });
    let passo = 24.0;
    let mut x = area.left() + (area.width() % passo) / 2.0;
    while x < area.right() {
        p.vline(x, area.y_range(), Stroke::new(1.0, linee));
        x += passo;
    }
    let mut y = area.top() + (area.height() % passo) / 2.0;
    while y < area.bottom() {
        p.hline(area.x_range(), y, Stroke::new(1.0, linee));
        y += passo;
    }
    // In pixel veri, come nel giro, poi riportati ai punti di egui.
    let ppp = ui.ctx().pixels_per_point();
    let centro = area.center() * ppp;
    let mut pezzi = [mirino::Pezzo::default(); mirino::MAX_PEZZI];
    let n = mirino::pezzi(m, centro.x, centro.y, ppp, &mut pezzi);
    for q in &pezzi[..n] {
        let c = colore32(q.colore);
        match q.anello {
            Some((interno, esterno)) => {
                let cx = (q.x + q.w / 2.0) / ppp;
                let cy = (q.y + q.h / 2.0) / ppp;
                p.circle_stroke(
                    egui::pos2(cx, cy),
                    (interno + esterno) / 2.0 / ppp,
                    Stroke::new((esterno - interno) / ppp, c),
                );
            }
            None => {
                let r = egui::Rect::from_min_size(
                    egui::pos2(q.x / ppp, q.y / ppp),
                    egui::vec2(q.w / ppp, q.h / ppp),
                );
                p.rect_filled(r, CornerRadius::ZERO, c);
            }
        }
    }
}

fn valore(ui: &mut Ui, v: &mut f32, (min, max): (f32, f32), attivo: bool) -> bool {
    ui.add_enabled(attivo, egui::DragValue::new(v).range(min..=max).speed(0.1).max_decimals(1).suffix(" px"))
        .changed()
}

/// L'editor del mirino. Vero se è cambiato.
pub fn mirino(ui: &mut Ui, c: &mut Config) -> bool {
    let prima = c.mirino;
    anteprima(ui, &c.mirino, c.colori_stanza());
    let m = &mut c.mirino;
    egui::Grid::new("mirino").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Forma");
        ui.horizontal(|ui| {
            for f in Forma::TUTTE {
                ui.selectable_value(&mut m.forma, f, f.nome());
            }
        });
        ui.end_row();
        ui.label(if m.forma == Forma::Cerchio { "Raggio" } else { "Lunghezza" });
        valore(ui, &mut m.lunghezza, LIMITI_LUNGHEZZA, m.forma != Forma::Punto);
        ui.end_row();
        ui.label("Spessore");
        valore(ui, &mut m.spessore, LIMITI_SPESSORE, true);
        ui.end_row();
        ui.label("Spazio dal centro");
        valore(ui, &mut m.spazio, LIMITI_SPAZIO, m.forma == Forma::Croce);
        ui.end_row();
        ui.label("Bordo");
        valore(ui, &mut m.bordo, LIMITI_BORDO, true);
        ui.end_row();
        ui.label("Colore");
        ui.horizontal(|ui| {
            egui::color_picker::color_edit_button_srgb(ui, &mut m.colore);
            if ui.button("Come prima").clicked() {
                *m = Mirino::default();
            }
        });
        ui.end_row();
    });
    c.mirino != prima
}

/// I colori dei bersagli, della stanza e la griglia. Vero se sono cambiati.
pub fn aspetto(ui: &mut Ui, c: &mut Config) -> bool {
    let (colori, tema, personale, griglia, aa) = (c.bersagli, c.tema, c.stanza, c.griglia, c.antialiasing);
    egui::Grid::new("aspetto").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Bersaglio");
        egui::color_picker::color_edit_button_srgb(ui, &mut c.bersagli.normale);
        ui.end_row();
        ui.label("Col mirino sopra");
        egui::color_picker::color_edit_button_srgb(ui, &mut c.bersagli.guardato);
        ui.end_row();
        ui.label("Colpito");
        egui::color_picker::color_edit_button_srgb(ui, &mut c.bersagli.colpito);
        ui.end_row();
        ui.label("");
        if ui.button("Colori di base").clicked() {
            c.bersagli = ColoriBersaglio::default();
        }
        ui.end_row();
        ui.label("Stanza");
        ui.horizontal(|ui| {
            // Un tema rimette i suoi colori; dopo un colore cambiato a mano nessun tema resta acceso.
            for t in Tema::TUTTI {
                if ui.selectable_label(c.stanza.is_none() && c.tema == t, t.nome()).clicked() {
                    c.tema = t;
                    c.stanza = None;
                }
            }
        });
        ui.end_row();
        let mut s = c.stanza.unwrap_or_else(|| StanzaPersonale::da(&c.tema.colori()));
        let prima = s;
        for (nome, colore) in [
            ("Pareti", &mut s.pareti),
            ("Pavimento", &mut s.pavimento),
            ("Soffitto", &mut s.soffitto),
            ("Righe", &mut s.linee),
        ] {
            ui.label(nome);
            egui::color_picker::color_edit_button_srgb(ui, colore);
            ui.end_row();
        }
        if s != prima {
            c.stanza = Some(s);
        }
        ui.label("Antialiasing");
        ui.horizontal(|ui| {
            for a in crate::config::ANTIALIASING {
                let nome = if a == 1 { "Spento".to_string() } else { format!("{a}x") };
                ui.selectable_value(&mut c.antialiasing, a, nome);
            }
        });
        ui.end_row();
        ui.label("Griglia");
        ui.horizontal(|ui| {
            for g in Griglia::TUTTE {
                ui.selectable_value(&mut c.griglia, g, g.nome());
            }
        });
        ui.end_row();
    });
    // La stanza del tema con le tre sfere: come si vedranno nel giro.
    let (area, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 90.0), Sense::hover());
    let p = ui.painter_at(area);
    let stanza = c.colori_stanza();
    p.rect_filled(area, CornerRadius::same(8), colore3(stanza.pareti));
    let f = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    for (i, (col, nome)) in [
        (f(c.bersagli.normale), "bersaglio"),
        (f(c.bersagli.guardato), "mirino sopra"),
        (f(c.bersagli.colpito), "colpito"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = area.left() + area.width() * (i as f32 * 2.0 + 1.0) / 6.0;
        p.circle_filled(egui::pos2(x, area.top() + 36.0), 20.0, col);
        p.text(
            egui::pos2(x, area.bottom() - 14.0),
            egui::Align2::CENTER_CENTER,
            nome,
            egui::FontId::proportional(12.0),
            colore3(stanza.linee)
                .lerp_to_gamma(Color32::from_gray(if stanza.pareti[0] > 0.4 { 20 } else { 230 }), 0.7),
        );
    }
    c.bersagli != colori
        || c.tema != tema
        || c.stanza != personale
        || c.griglia != griglia
        || c.antialiasing != aa
}

/// Interruttore e volume. `Some(true)`: "Senti"; `Some(false)`: cambiati; `None`: niente.
/// La pagina dei suoni: acceso, volume e il timbro di ogni suono, ognuno con "Senti". `Some(None)` se le
/// impostazioni sono cambiate, `Some(Some(i))` per sentire il timbro `i` (`u8::MAX` = quello del colpo).
pub fn suoni(ui: &mut Ui, c: &mut Config, guasto: bool) -> Option<Option<u8>> {
    use crate::suoni::{NESSUNO, Suono, TIMBRI, indice};
    let mut esito = None;
    egui::Grid::new("suoni").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Suoni");
        if ui.checkbox(&mut c.suoni, "accesi").changed() {
            esito = Some(None);
        }
        ui.end_row();
        ui.label("Volume");
        ui.horizontal(|ui| {
            let r = ui.add_enabled(
                c.suoni,
                egui::Slider::new(&mut c.volume, LIMITI_VOLUME.0..=LIMITI_VOLUME.1).step_by(1.0).suffix("%"),
            );
            if r.changed() {
                esito = Some(None);
            }
            // Si sente a mouse rilasciato, col volume nuovo.
            if ui.add_enabled(c.suoni && c.volume > 0.0, egui::Button::new("Senti")).clicked()
                || r.drag_stopped()
            {
                esito = Some(Some(u8::MAX));
            }
        });
        ui.end_row();
        for s in Suono::TUTTI {
            ui.label(match s {
                Suono::Sparo => "Sparo (scenari a clic)",
                Suono::Raffica => "Raffica (tasto tenuto)",
                Suono::Colpo => "Bersaglio colpito",
                Suono::Errore => "Colpo a vuoto",
                Suono::Comparsa => "Bersaglio che compare",
            });
            ui.horizontal(|ui| {
                let scelto = c.timbri.di(s);
                let prima = scelto.clone();
                ui.add_enabled_ui(c.suoni, |ui| {
                    egui::ComboBox::from_id_salt(("timbro", s as u8))
                        .selected_text(scelto.as_str())
                        .width(140.0)
                        .height(420.0)
                        .show_ui(ui, |ui| {
                            for nome in TIMBRI {
                                ui.selectable_value(scelto, nome.to_string(), nome);
                            }
                            ui.selectable_value(scelto, NESSUNO.to_string(), NESSUNO);
                        });
                });
                let i = indice(scelto);
                if *scelto != prima {
                    // Scelto un timbro nuovo: si salva e si sente subito ("Off" si salva e basta).
                    esito = Some(i.map(|i| i as u8));
                }
                if ui
                    .add_enabled(c.suoni && c.volume > 0.0 && i.is_some(), egui::Button::new("Senti"))
                    .clicked()
                {
                    esito = Some(i.map(|i| i as u8));
                }
            });
            ui.end_row();
        }
    });
    if guasto && c.suoni {
        ui.label(
            RichText::new("Uscita audio non disponibile").color(Color32::from_rgb(255, 210, 122)).size(13.0),
        );
    }
    esito
}

#[cfg(test)]
mod test {
    use super::*;

    /// Il mirino più grande che il menu permette sta tutto nell'anteprima (a scala 1, come nel giro a 1080p),
    /// per ogni forma: nel giro si vede intero, e l'anteprima deve mostrarlo uguale.
    #[test]
    fn il_mirino_piu_grande_sta_nell_anteprima() {
        for forma in [Forma::Croce, Forma::Punto, Forma::Cerchio] {
            let m = Mirino {
                forma,
                lunghezza: LIMITI_LUNGHEZZA.1,
                spessore: LIMITI_SPESSORE.1,
                spazio: LIMITI_SPAZIO.1,
                bordo: LIMITI_BORDO.1,
                colore: [255, 255, 255],
            };
            let mut pezzi = [mirino::Pezzo::default(); mirino::MAX_PEZZI];
            let n = mirino::pezzi(&m, 0.0, 0.0, 1.0, &mut pezzi);
            for q in &pezzi[..n] {
                let fuori = q.x.abs().max((q.x + q.w).abs()).max(q.y.abs()).max((q.y + q.h).abs());
                assert!(fuori <= ALTEZZA_ANTEPRIMA / 2.0, "{forma:?}: {fuori}");
            }
        }
    }
}
