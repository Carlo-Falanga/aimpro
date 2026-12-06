//! Le playlist: elenchi di scenari da giocare uno dopo l'altro, ognuno un certo numero di volte. Quelle di aimpro
//! nascono dalla libreria (una per categoria e un riscaldamento); quelle di chi gioca stanno nelle impostazioni.
//!
//! La playlist in corso (`InCorso`) vive nella home finché aimpro è aperto: a ogni giro finito dello scenario di
//! turno conta un giro, e quando lo scenario ha fatto tutte le sue volte passa al prossimo.

use serde::{Deserialize, Serialize};

use crate::scenari::{Categoria, Scenario};

/// Le playlist di chi gioca, al massimo.
pub const MAX_PLAYLIST: usize = 50;
/// Le voci di una playlist, al massimo.
pub const MAX_VOCI: usize = 60;
/// Quante volte si può ripetere uno scenario in una playlist, al massimo.
pub const MAX_VOLTE: u32 = 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voce {
    pub scenario: String,
    #[serde(default = "uno")]
    pub volte: u32,
}

fn uno() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub nome: String,
    #[serde(default)]
    pub voci: Vec<Voce>,
}

impl Playlist {
    pub fn nuova(nome: &str) -> Self {
        Playlist { nome: nome.trim().to_string(), voci: Vec::new() }
    }

    /// Aggiunge lo scenario in fondo; se è già l'ultimo, gli aggiunge una volta.
    pub fn aggiungi(&mut self, scenario: &str) {
        let pieno = self.voci.len() >= MAX_VOCI;
        match self.voci.last_mut() {
            Some(v) if v.scenario == scenario => v.volte = (v.volte + 1).min(MAX_VOLTE),
            _ if !pieno => self.voci.push(Voce { scenario: scenario.to_string(), volte: 1 }),
            _ => {}
        }
    }

    /// La stessa playlist senza le voci il cui scenario non c'è (un file tolto o rinominato): giocarle
    /// fermerebbe la playlist, perché il giro dello scenario di riserva non conta.
    pub fn solo_esistenti(&self, scenari: &[Scenario]) -> Playlist {
        let voci = self.voci.iter().filter(|v| scenari.iter().any(|s| s.id == v.scenario)).cloned().collect();
        Playlist { nome: self.nome.clone(), voci }
    }

    /// Le voci in ordine casuale (Fisher-Yates con un xorshift dal seme).
    pub fn mescola(&mut self, seme: u64) {
        let mut x = seme | 1;
        for i in (1..self.voci.len()).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.voci.swap(i, (x % (i as u64 + 1)) as usize);
        }
    }

    /// I giri in tutto.
    pub fn giri(&self) -> u32 {
        self.voci.iter().map(|v| v.volte).sum()
    }

    /// Nome non vuoto (al più 40 caratteri), voci con volte fra 1 e `MAX_VOLTE`, al più `MAX_VOCI`.
    pub fn normalizzata(mut self) -> Self {
        self.nome = self.nome.trim().chars().take(40).collect();
        self.voci.retain(|v| !v.scenario.trim().is_empty());
        self.voci.truncate(MAX_VOCI);
        for v in &mut self.voci {
            v.volte = v.volte.clamp(1, MAX_VOLTE);
        }
        self
    }
}

/// Le playlist di aimpro: un riscaldamento col primo scenario di ogni categoria, poi una per categoria con tutti i
/// suoi scenari. Solo gli scenari di aimpro (non quelli dei file di chi gioca).
pub fn di_aimpro(scenari: &[Scenario]) -> Vec<Playlist> {
    let di_aimpro = || scenari.iter().filter(|s| s.file.is_none());
    let mut v = Vec::new();
    let mut riscaldamento = Playlist::nuova("Warmup");
    for c in Categoria::TUTTE {
        if let Some(s) = di_aimpro().find(|s| s.categoria == c) {
            riscaldamento.aggiungi(&s.id);
        }
    }
    v.push(riscaldamento);
    for c in Categoria::TUTTE {
        let mut p = Playlist::nuova(c.nome());
        for s in di_aimpro().filter(|s| s.categoria == c) {
            p.aggiungi(&s.id);
        }
        if !p.voci.is_empty() {
            v.push(p);
        }
    }
    v
}

/// Le playlist di chi gioca, sistemate: senza nome vuoto, senza nomi doppi (anche con quelle di aimpro), al più
/// `MAX_PLAYLIST`.
pub fn normalizzate(v: Vec<Playlist>, di_aimpro: &[Playlist]) -> Vec<Playlist> {
    let mut fuori: Vec<Playlist> = Vec::new();
    for p in v.into_iter().map(Playlist::normalizzata) {
        let doppia = |q: &Playlist| q.nome.eq_ignore_ascii_case(&p.nome);
        if p.nome.is_empty() || fuori.iter().any(doppia) || di_aimpro.iter().any(doppia) {
            continue;
        }
        fuori.push(p);
        if fuori.len() == MAX_PLAYLIST {
            break;
        }
    }
    fuori
}

/// Quale playlist: una di aimpro o una di chi gioca, per nome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scelta {
    pub mia: bool,
    pub nome: String,
}

/// La playlist che si sta giocando.
#[derive(Clone, Debug, PartialEq)]
pub struct InCorso {
    pub playlist: Playlist,
    pub mia: bool,
    /// La voce di turno; uguale al numero di voci quando la playlist è finita.
    pub indice: usize,
    /// I giri fatti di ogni voce.
    pub fatti: Vec<u32>,
}

impl InCorso {
    pub fn nuova(playlist: Playlist, mia: bool) -> Self {
        let fatti = vec![0; playlist.voci.len()];
        InCorso { playlist, mia, indice: 0, fatti }
    }

    pub fn scelta(&self) -> Scelta {
        Scelta { mia: self.mia, nome: self.playlist.nome.clone() }
    }

    /// Lo scenario di turno; `None` a playlist finita.
    pub fn attuale(&self) -> Option<&str> {
        self.playlist.voci.get(self.indice).map(|v| v.scenario.as_str())
    }

    pub fn finita(&self) -> bool {
        self.indice >= self.playlist.voci.len()
    }

    /// La voce `i` ha fatto tutte le sue volte.
    pub fn fatta(&self, i: usize) -> bool {
        self.playlist.voci.get(i).is_some_and(|v| self.fatti[i] >= v.volte)
    }

    /// Un giro finito dello scenario `id`: conta solo se è quello di turno. Dice se la voce è passata alla prossima.
    pub fn giro_fatto(&mut self, id: &str) -> bool {
        if self.attuale() != Some(id) {
            return false;
        }
        self.fatti[self.indice] += 1;
        if self.fatta(self.indice) {
            self.indice += 1;
            return true;
        }
        false
    }

    /// Salta alla voce dopo (anche a una già fatta: si rigioca).
    pub fn avanti(&mut self) {
        self.indice = (self.indice + 1).min(self.playlist.voci.len());
    }

    pub fn indietro(&mut self) {
        self.indice = self.indice.saturating_sub(1);
    }

    /// Torna alla voce `i`.
    pub fn vai(&mut self, i: usize) {
        if i < self.playlist.voci.len() {
            self.indice = i;
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::scenari::di_aimpro as libreria;

    fn tre() -> Playlist {
        let mut p = Playlist::nuova("  Mia  ");
        p.aggiungi("a");
        p.aggiungi("a");
        p.aggiungi("b");
        p.aggiungi("c");
        p
    }

    #[test]
    fn aggiungere_lo_stesso_scenario_di_fila_aumenta_le_volte() {
        let p = tre();
        assert_eq!(p.nome, "Mia");
        assert_eq!(
            p.voci.iter().map(|v| (v.scenario.as_str(), v.volte)).collect::<Vec<_>>(),
            [("a", 2), ("b", 1), ("c", 1)]
        );
        assert_eq!(p.giri(), 4);
    }

    #[test]
    fn una_playlist_si_gioca_in_ordine_con_le_ripetizioni() {
        let mut g = InCorso::nuova(tre(), true);
        assert_eq!(g.attuale(), Some("a"));
        // Un giro di un altro scenario non conta.
        assert!(!g.giro_fatto("b"));
        assert!(!g.giro_fatto("a"));
        assert_eq!((g.attuale(), g.fatti[0]), (Some("a"), 1));
        assert!(g.giro_fatto("a"), "a ha fatto le sue due volte");
        assert!(g.fatta(0));
        assert_eq!(g.attuale(), Some("b"));
        assert!(g.giro_fatto("b"));
        assert!(g.giro_fatto("c"));
        assert!(g.finita());
        assert_eq!(g.attuale(), None);
        assert!(!g.giro_fatto("c"), "a playlist finita non conta più niente");
    }

    #[test]
    fn avanti_indietro_e_vai() {
        let mut g = InCorso::nuova(tre(), false);
        g.indietro();
        assert_eq!(g.indice, 0);
        g.avanti();
        g.avanti();
        assert_eq!(g.attuale(), Some("c"));
        g.avanti();
        g.avanti();
        assert!(g.finita());
        g.vai(1);
        assert_eq!(g.attuale(), Some("b"));
        g.vai(9);
        assert_eq!(g.attuale(), Some("b"));
    }

    #[test]
    fn mescolare_tiene_le_stesse_voci() {
        let mut p = Playlist::nuova("x");
        for i in 0..10 {
            p.aggiungi(&format!("s{i}"));
        }
        let prima = p.voci.clone();
        p.mescola(42);
        assert_ne!(p.voci, prima);
        let mut a = p.voci.clone();
        a.sort_by(|x, y| x.scenario.cmp(&y.scenario));
        let mut b = prima;
        b.sort_by(|x, y| x.scenario.cmp(&y.scenario));
        assert_eq!(a, b);
    }

    #[test]
    fn le_playlist_di_aimpro_sono_un_riscaldamento_e_una_per_categoria() {
        let s = libreria();
        let p = di_aimpro(&s);
        let nomi: Vec<&str> = p.iter().map(|p| p.nome.as_str()).collect();
        assert_eq!(
            nomi,
            [
                "Warmup",
                "Static Clicking",
                "Target Switching",
                "Dynamic Clicking",
                "Smooth Tracking",
                "Reactive Tracking"
            ]
        );
        assert_eq!(p[0].voci.len(), 5);
        assert_eq!(p[0].voci[0].scenario, s[0].id);
        assert_eq!(p.iter().skip(1).map(|p| p.voci.len()).sum::<usize>(), s.len());
        assert!(p.iter().all(|p| p.voci.iter().all(|v| s.iter().any(|x| x.id == v.scenario))));
    }

    #[test]
    fn le_playlist_mie_senza_nome_doppie_o_troppo_lunghe_si_sistemano() {
        let aimpro = di_aimpro(&libreria());
        let mut lunga = Playlist::nuova("Lunga");
        for i in 0..100 {
            lunga.voci.push(Voce { scenario: format!("s{i}"), volte: 0 });
        }
        let v = vec![Playlist::nuova("   "), tre(), Playlist::nuova("mia"), Playlist::nuova("warmup"), lunga];
        let n = normalizzate(v, &aimpro);
        assert_eq!(n.iter().map(|p| p.nome.as_str()).collect::<Vec<_>>(), ["Mia", "Lunga"]);
        assert_eq!(n[1].voci.len(), MAX_VOCI);
        assert!(n[1].voci.iter().all(|v| v.volte == 1));
    }
}
