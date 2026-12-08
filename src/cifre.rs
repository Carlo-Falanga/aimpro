//! Le cifre del giro (tempo, conto alla rovescia, punteggio e precisione) in Roboto Bold, come la home (Carlo,
//! 06/12/2026: niente cifre a sette segmenti "da tabellone dei treni"). I glifi `0`-`9` e `%` si disegnano una volta
//! sola all'avvio in un atlante a un canale, con i suoi mipmap; nel frame il giro mette solo dei rettangoli con le
//! coordinate dell'atlante, senza allocare.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};

/// I caratteri dell'atlante, nell'ordine delle celle.
pub const CARATTERI: &str = "0123456789%FPS";
/// Le celle del segno di percento e delle lettere di "FPS".
pub const PERCENTO: usize = 10;
pub const FPS: [usize; 3] = [11, 12, 13];
/// Pixel per em dei glifi nell'atlante: le cifre ne vengono alte circa 142, più del conto alla rovescia a 1080p.
const DIMENSIONE: f32 = 230.0;
/// Margine attorno a ogni glifo, in pixel dell'atlante: tiene separati i glifi anche nei mipmap piccoli.
pub const MARGINE: u32 = 8;

#[derive(Clone, Copy, Debug, Default)]
pub struct Cella {
    /// Bordo sinistro e larghezza nell'atlante, in pixel.
    pub x: u32,
    pub larghezza: u32,
    /// Di quanto si va avanti dopo questo carattere, in pixel dell'atlante.
    pub avanzo: f32,
}

pub struct Cifre {
    pub larghezza: u32,
    pub altezza: u32,
    /// I livelli dell'atlante, dal più grande: ognuno metà del precedente.
    pub livelli: Vec<Vec<u8>>,
    pub celle: [Cella; 14],
    /// Dalla cima della cella alla linea di base, in pixel dell'atlante.
    pub base: f32,
    /// L'altezza di una cifra (lo zero, dalla linea di base in su).
    pub altezza_cifra: f32,
}

impl Cifre {
    pub fn prepara() -> Cifre {
        let font = FontRef::try_from_slice(include_bytes!("../font/Roboto-Bold.ttf")).expect("Roboto Bold");
        let scala = PxScale::from(DIMENSIONE);
        let f = font.as_scaled(scala);
        // L'ingombro di tutti i glifi rispetto alla linea di base, e l'altezza dello zero.
        let (mut su, mut giu) = (0.0f32, 0.0f32);
        let mut altezza_cifra = 0.0;
        for c in CARATTERI.chars() {
            let g = f.glyph_id(c).with_scale_and_position(scala, point(0.0, 0.0));
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                su = su.min(b.min.y);
                giu = giu.max(b.max.y);
                if c == '0' {
                    altezza_cifra = -b.min.y;
                }
            }
        }
        let base = MARGINE as f32 + (-su).ceil();
        let altezza = base as u32 + giu.ceil() as u32 + MARGINE;
        let mut celle = [Cella::default(); 14];
        let mut x = 0;
        for (i, c) in CARATTERI.chars().enumerate() {
            let avanzo = f.h_advance(f.glyph_id(c));
            let larghezza = avanzo.ceil() as u32 + 2 * MARGINE;
            celle[i] = Cella { x, larghezza, avanzo };
            x += larghezza;
        }
        let larghezza = x;
        let mut pixel = vec![0u8; (larghezza * altezza) as usize];
        for (i, c) in CARATTERI.chars().enumerate() {
            let origine = point((celle[i].x + MARGINE) as f32, base);
            let g = f.glyph_id(c).with_scale_and_position(scala, origine);
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, copertura| {
                    let px = b.min.x as i32 + gx as i32;
                    let py = b.min.y as i32 + gy as i32;
                    if (0..larghezza as i32).contains(&px) && (0..altezza as i32).contains(&py) {
                        let v = &mut pixel[(py as u32 * larghezza + px as u32) as usize];
                        *v = (*v).max((copertura.clamp(0.0, 1.0) * 255.0).round() as u8);
                    }
                });
            }
        }
        let livelli = mipmap(pixel, larghezza, altezza);
        Cifre { larghezza, altezza, livelli, celle, base, altezza_cifra }
    }

    /// La larghezza a schermo del carattere `i` con le cifre alte `h` pixel.
    pub fn avanzo(&self, i: usize, h: f32) -> f32 {
        self.celle[i].avanzo * h / self.altezza_cifra
    }
}

/// I livelli dei mipmap: ognuno la media di 2x2 pixel del precedente, finché un lato arriva a 1.
fn mipmap(primo: Vec<u8>, mut w: u32, mut h: u32) -> Vec<Vec<u8>> {
    let mut livelli = vec![primo];
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let p = livelli.last().unwrap();
        let mut n = vec![0u8; (nw * nh) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut somma = 0u32;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let sx = (2 * x + dx).min(w - 1);
                    let sy = (2 * y + dy).min(h - 1);
                    somma += u32::from(p[(sy * w + sx) as usize]);
                }
                n[(y * nw + x) as usize] = (somma / 4) as u8;
            }
        }
        livelli.push(n);
        (w, h) = (nw, nh);
    }
    livelli
}

/// Quante cifre al più ha un numero del giro: i punti degli scenari di KovaaK's arrivano alle migliaia.
pub const MAX_CIFRE: usize = 6;

/// Le cifre di `n` (al massimo `MAX_CIFRE`, senza zeri davanti) in `out`, dalla più significativa; dice quante sono.
pub fn cifre_di(n: u32, out: &mut [usize; MAX_CIFRE]) -> usize {
    let n = n.min(999_999);
    let mut quante = 1;
    while quante < MAX_CIFRE && n >= 10u32.pow(quante as u32) {
        quante += 1;
    }
    let mut resto = n;
    for i in (0..quante).rev() {
        out[i] = (resto % 10) as usize;
        resto /= 10;
    }
    quante
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn l_atlante_ha_tutti_i_glifi_e_i_mipmap() {
        let c = Cifre::prepara();
        assert!(c.altezza_cifra > 130.0 && c.altezza_cifra < 150.0, "{}", c.altezza_cifra);
        assert_eq!(c.livelli[0].len(), (c.larghezza * c.altezza) as usize);
        assert_eq!(c.livelli.last().unwrap().len(), 1);
        // Le cifre di Roboto hanno tutte lo stesso avanzo: il tempo non balla mentre scende.
        let a = c.celle[0].avanzo;
        assert!(c.celle[..10].iter().all(|x| (x.avanzo - a).abs() < 1e-3));
        // Ogni cella ha dell'inchiostro.
        for cella in c.celle {
            let pieni = (0..c.altezza)
                .flat_map(|y| (cella.x..cella.x + cella.larghezza).map(move |x| (x, y)))
                .filter(|&(x, y)| c.livelli[0][(y * c.larghezza + x) as usize] > 128)
                .count();
            assert!(pieni > 500, "cella a {}: {pieni}", cella.x);
        }
    }

    #[test]
    fn le_cifre_di_un_numero() {
        let mut o = [0; MAX_CIFRE];
        assert_eq!((cifre_di(7, &mut o), o[0]), (1, 7));
        assert_eq!((cifre_di(42, &mut o), o[..2].to_vec()), (2, vec![4, 2]));
        assert_eq!((cifre_di(1234, &mut o), o[..4].to_vec()), (4, vec![1, 2, 3, 4]));
        assert_eq!((cifre_di(100, &mut o), o[..3].to_vec()), (3, vec![1, 0, 0]));
        assert_eq!((cifre_di(5_000_000, &mut o), o), (6, [9; 6]));
    }
}
