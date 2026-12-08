// La scena di aimpro: la stanza a griglia, le sfere (calcolate per pixel, senza mesh) e i rettangoli del mirino e
// del tempo. Una sola texture, l'atlante delle cifre (`cifre.rs`); niente buffer di profondità: la stanza è un parallelepipedo visto da dentro, ogni pixel ne
// vede una faccia sola, e le sfere si disegnano sopra (si toccano di rado: l'ordine delle istanze basta).

// Quello che cambia a ogni frame arriva come costanti immediate (root constants di DirectX 12, 128 byte): stanno
// nella lista dei comandi, senza buffer da copiare.
struct Immediati {
    vp: mat4x4<f32>,
    // x tempo di gioco in secondi (il moto delle sfere), y indice della sfera guardata (-1 nessuna),
    // z 1 se nel tracking si sta sparando (la sfera guardata prende il colore "colpito"), w libero
    tempo: vec4<f32>,
    destra: vec4<f32>,
    su: vec4<f32>,
    // larghezza, altezza in pixel, frazione di tempo rimasta, scala dell'interfaccia
    schermo: vec4<f32>,
};

var<immediate> f: Immediati;

// Una sfera: il suo tratto di moto. moto = imbardata e beccheggio di partenza, velocità (radianti al secondo);
// altro = istante di partenza (secondi di gioco), raggio, distanza dall'occhio, istante in cui compare.
struct Sfera {
    moto: vec4<f32>,
    altro: vec4<f32>,
};

// Un corpo degli scenari di KovaaK's (`grafica::CorpoGpu`).
struct Corpo {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
    e: vec4<f32>,
};

// Quello che nel giro cambia di rado (l'occhio, i colori dei bersagli, il tema della stanza, la zona dei rimbalzi e
// i tratti delle sfere) sta in un buffer, riscritto solo quando cambia: a una sfera colpita o a un cambio di
// direzione, non a ogni frame.
struct Uniformi {
    occhio: vec4<f32>,
    bersaglio_normale: vec4<f32>,
    bersaglio_guardato: vec4<f32>,
    bersaglio_colpito: vec4<f32>,
    pavimento: vec4<f32>,
    soffitto: vec4<f32>,
    pareti: vec4<f32>,
    linee: vec4<f32>,
    // imbardata minima, massima, beccheggio minimo, massimo dei centri
    zona: vec4<f32>,
    // le sfere in campo
    sfere: array<Sfera, 8>,
    // i corpi in campo (scenari di KovaaK's)
    corpi: array<Corpo, 16>,
};

@group(0) @binding(0) var<uniform> u: Uniformi;
// L'atlante delle cifre in Roboto Bold (`cifre.rs`): un canale, con i mipmap.
@group(0) @binding(1) var atlante: texture_2d<f32>;
@group(0) @binding(2) var campionatore: sampler;

// Il colore di un bersaglio dal suo stato: 0 normale, 1 guardato (il mirino ci sta sopra), 2 colpito.
fn colore_bersaglio(stato: f32) -> vec3<f32> {
    if (stato > 1.5) {
        return u.bersaglio_colpito.rgb;
    }
    if (stato > 0.5) {
        return u.bersaglio_guardato.rgb;
    }
    return u.bersaglio_normale.rgb;
}

// ---------------------------------------------------------------- stanza

struct UscitaStanza {
    @builtin(position) pos: vec4<f32>,
    @location(0) mondo: vec3<f32>,
    @location(1) normale: vec3<f32>,
};

@vertex
fn vs_stanza(@location(0) pos: vec3<f32>, @location(1) normale: vec3<f32>) -> UscitaStanza {
    var o: UscitaStanza;
    o.pos = f.vp * vec4<f32>(pos, 1.0);
    o.mondo = pos;
    o.normale = normale;
    return o;
}

fn linee(uv: vec2<f32>, passo: f32) -> f32 {
    let q = uv / passo;
    let d = abs(fract(q - 0.5) - 0.5) / fwidth(q);
    return 1.0 - min(min(d.x, d.y), 1.0);
}

@fragment
fn fs_stanza(i: UscitaStanza) -> @location(0) vec4<f32> {
    let n = abs(i.normale);
    var uv: vec2<f32>;
    var base: vec3<f32>;
    // La normale del pavimento guarda in alto (y > 0): pavimento; in basso: soffitto.
    if (n.y > 0.5) {
        uv = i.mondo.xz;
        base = select(u.soffitto.rgb, u.pavimento.rgb, i.normale.y > 0.0);
    } else if (n.x > 0.5) {
        uv = i.mondo.zy;
        base = u.pareti.rgb;
    } else {
        uv = i.mondo.xy;
        base = u.pareti.rgb;
    }
    // Le righe: u.linee.w è la griglia (0 nessuna, 1 una ogni 4 m, 2 anche una al metro).
    var l = 0.0;
    if (u.linee.w > 0.5) {
        l = linee(uv, 4.0);
    }
    if (u.linee.w > 1.5) {
        l = max(l, linee(uv, 1.0) * 0.35);
    }
    var c = mix(base, u.linee.rgb, l * 0.8);
    let distanza = length(i.mondo - u.occhio.xyz);
    c = c * mix(1.0, 0.72, clamp(distanza / 30.0, 0.0, 1.0));
    return vec4<f32>(c, 1.0);
}

// ---------------------------------------------------------------- sfere

// x riportato in [lo, hi] come una palla che rimbalza ai bordi: lo stesso conto di `giro::rifletti`.
fn rifletti(x: f32, lo: f32, hi: f32) -> f32 {
    let w = hi - lo;
    if (w <= 0.0) {
        return lo;
    }
    let d = x - lo;
    let p = d - 2.0 * w * floor(d / (2.0 * w));
    return select(lo + 2.0 * w - p, lo + p, p <= w);
}

// Il centro della sfera al tempo di gioco di questo frame, come in `Giro::centro_a`.
fn centro(s: Sfera) -> vec3<f32> {
    let dt = f.tempo.x - s.altro.x;
    let imb = rifletti(s.moto.x + s.moto.z * dt, u.zona.x, u.zona.y);
    let bec = rifletti(s.moto.y + s.moto.w * dt, u.zona.z, u.zona.w);
    let cp = cos(bec);
    // Una distanza negativa: la sfera è appoggiata alla parete di fronte, a -altro.z lungo l'asse, quindi più
    // lontana di lato (come `Regole::distanza_lungo`).
    var distanza = s.altro.z;
    if (distanza < 0.0) {
        distanza = -distanza / (cos(imb) * cp);
    }
    return u.occhio.xyz + vec3<f32>(sin(imb) * cp, sin(bec), -cos(imb) * cp) * distanza;
}

struct UscitaSfera {
    @builtin(position) pos: vec4<f32>,
    @location(0) mondo: vec3<f32>,
    // xyz centro, w raggio: uguali per tutto il quadrato
    @location(1) @interpolate(flat) sfera: vec4<f32>,
    @location(2) @interpolate(flat) indice: u32,
};

@vertex
fn vs_sfera(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> UscitaSfera {
    // Un quadrato di due triangoli rivolto alla camera, un po' più grande della sfera; un'istanza per sfera.
    var angoli = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let s = u.sfere[i];
    let c = centro(s);
    let r = s.altro.y;
    let a = angoli[v];
    let p = c + (f.destra.xyz * a.x + f.su.xyz * a.y) * r * 1.6;
    var o: UscitaSfera;
    o.pos = f.vp * vec4<f32>(p, 1.0);
    if (f.tempo.x < s.altro.w) {
        // Non ancora comparsa (scenari di reazione): il quadrato va fuori dal volume visibile e non si disegna.
        o.pos = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    }
    o.mondo = p;
    o.sfera = vec4<f32>(c, r);
    o.indice = i;
    return o;
}

// Il colore della sfera nel punto con normale n, visto in direzione rd.
fn colore_sfera(n: vec3<f32>, rd: vec3<f32>, indice: u32) -> vec3<f32> {
    let luce = normalize(vec3<f32>(0.35, 0.8, 0.45));
    let diffusa = max(dot(n, luce), 0.0);
    let bordo = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
    return vec3<f32>(1.0, 0.69, 0.13) * (0.38 + 0.62 * diffusa) + vec3<f32>(1.0, 0.9, 0.6) * bordo * 0.35;
}

@fragment
fn fs_sfera(i: UscitaSfera) -> @location(0) vec4<f32> {
    let c = i.sfera.xyz;
    let r = i.sfera.w;
    let rd = normalize(i.mondo - u.occhio.xyz);
    let oc = c - u.occhio.xyz;
    let b = dot(oc, rd);
    let d2 = dot(oc, oc) - b * b;
    let dist = sqrt(max(d2, 0.0)) - r;
    // Bordo morbido largo un pixel; con l'antialiasing spento (u.occhio.w = 1) bordo netto.
    var alfa = clamp(0.5 - dist / max(fwidth(dist), 1e-6), 0.0, 1.0);
    if (u.occhio.w < 1.5) {
        alfa = select(0.0, 1.0, dist <= 0.0);
    }
    if (alfa <= 0.0) {
        discard;
    }
    let h = sqrt(max(r * r - d2, 0.0));
    let punto = u.occhio.xyz + rd * (b - h);
    let n = normalize(punto - c);
    // Lo stato per il colore: 1 quella guardata (2 se nel tracking si spara), 0 le altre.
    var stato = 0.0;
    if (f32(i.indice) == f.tempo.y) {
        stato = 1.0 + f.tempo.z;
    }
    let luce = normalize(vec3<f32>(0.35, 0.8, 0.45));
    let diffusa = max(dot(n, luce), 0.0);
    let bordo = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
    let colore = colore_bersaglio(stato);
    // Il riflesso sul bordo: lo stesso colore schiarito (con l'arancione di base è quello di prima).
    let col = colore * (0.38 + 0.62 * diffusa) + mix(colore, vec3<f32>(1.0), 0.6) * bordo * 0.35;
    return vec4<f32>(col * alfa, alfa);
}

// ---------------------------------------------------------------- corpi (scenari di KovaaK's)

// I piedi del corpo al tempo dei bersagli `tb`: la stessa formula di `bersagli::Tratto::posizione`.
fn piedi(c: Corpo, tb: f32) -> vec3<f32> {
    let dt = max(tb - c.a.x, 0.0);
    let v0 = c.b.xz;
    let voluta = c.c.xy;
    let dv = voluta - v0;
    let l = length(dv);
    var a = vec2<f32>(0.0);
    var ta = 0.0;
    if (l > 1e-6 && c.b.w > 0.0) {
        a = dv / l * c.b.w;
        ta = l / c.b.w;
    }
    var o: vec2<f32>;
    if (dt < ta) {
        o = v0 * dt + 0.5 * a * dt * dt;
    } else {
        o = v0 * ta + 0.5 * a * ta * ta + voluta * (dt - ta);
    }
    let y = c.a.z + c.b.y * dt - 0.5 * c.c.z * dt * dt;
    return vec3<f32>(c.a.y + o.x, y, c.a.w + o.y);
}

struct UscitaCorpo {
    @builtin(position) pos: vec4<f32>,
    @location(0) mondo: vec3<f32>,
    @location(1) @interpolate(flat) piedi: vec3<f32>,
    @location(2) @interpolate(flat) indice: u32,
};

@vertex
fn vs_corpo(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> UscitaCorpo {
    // Un quadrato rivolto alla camera che contiene il corpo e la testa.
    var angoli = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let c = u.corpi[i];
    let p = piedi(c, f.tempo.x * c.e.y);
    let cima = max(c.d.y, c.e.x + c.d.w);
    let centro = p + vec3<f32>(0.0, cima * 0.5, 0.0);
    // Metà della diagonale del volume che contiene il corpo: basta da qualunque lato lo si guardi.
    // In più qualche pixel di margine (un centesimo della distanza), per i raggi dell'antialiasing sul bordo.
    let mezzo = length(vec3<f32>(c.d.z, cima * 0.5, c.d.z)) * 1.05 + c.d.w + length(centro - u.occhio.xyz) * 0.01;
    let a = angoli[v];
    let q = centro + (f.destra.xyz * a.x + f.su.xyz * a.y) * mezzo;
    var o: UscitaCorpo;
    o.pos = f.vp * vec4<f32>(q, 1.0);
    if (f.tempo.x < c.c.w) {
        // Non ancora comparso, o non più in campo: fuori dal volume visibile.
        o.pos = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    }
    o.mondo = q;
    o.piedi = p;
    o.indice = i;
    return o;
}

// Il raggio `o + t d` contro la sfera di raggio r nell'origine: t d'ingresso, o -1.
fn tocca_sfera(o: vec3<f32>, d: vec3<f32>, r: f32) -> f32 {
    let a = dot(d, d);
    let b = dot(o, d);
    let c = dot(o, o) - r * r;
    let disc = b * b - a * c;
    if (disc < 0.0) {
        return -1.0;
    }
    let s = sqrt(disc);
    if ((-b + s) / a < 0.0) {
        return -1.0;
    }
    return max((-b - s) / a, 0.0);
}

// Cilindro verticale di raggio r e metà altezza h nell'origine; `n` riceve la normale.
fn tocca_cilindro(o: vec3<f32>, d: vec3<f32>, r: f32, h: f32, n: ptr<function, vec3<f32>>) -> f32 {
    let a = d.x * d.x + d.z * d.z;
    let b = o.x * d.x + o.z * d.z;
    let c = o.x * o.x + o.z * o.z - r * r;
    var lo = -1e9;
    var hi = 1e9;
    var nl = vec3<f32>(0.0);
    if (a > 1e-9) {
        let disc = b * b - a * c;
        if (disc < 0.0) {
            return -1.0;
        }
        let s = sqrt(disc);
        lo = (-b - s) / a;
        hi = (-b + s) / a;
        let p = o + d * lo;
        nl = normalize(vec3<f32>(p.x, 0.0, p.z));
    } else if (c > 0.0) {
        return -1.0;
    }
    if (abs(d.y) > 1e-9) {
        let t1 = (-h - o.y) / d.y;
        let t2 = (h - o.y) / d.y;
        let tmin = min(t1, t2);
        if (tmin > lo) {
            lo = tmin;
            nl = vec3<f32>(0.0, -sign(d.y), 0.0);
        }
        hi = min(hi, max(t1, t2));
    } else if (abs(o.y) > h) {
        return -1.0;
    }
    if (lo > hi || hi < 0.0) {
        return -1.0;
    }
    *n = nl;
    return max(lo, 0.0);
}

// Scatola di metà lati m nell'origine; `n` riceve la normale.
fn tocca_scatola(o: vec3<f32>, d: vec3<f32>, m: vec3<f32>, n: ptr<function, vec3<f32>>) -> f32 {
    let inv = 1.0 / d;
    let t1 = (-m - o) * inv;
    let t2 = (m - o) * inv;
    let tmin = min(t1, t2);
    let tmax = max(t1, t2);
    let lo = max(max(tmin.x, tmin.y), tmin.z);
    let hi = min(min(tmax.x, tmax.y), tmax.z);
    if (lo > hi || hi < 0.0) {
        return -1.0;
    }
    if (lo == tmin.x) {
        *n = vec3<f32>(-sign(d.x), 0.0, 0.0);
    } else if (lo == tmin.y) {
        *n = vec3<f32>(0.0, -sign(d.y), 0.0);
    } else {
        *n = vec3<f32>(0.0, 0.0, -sign(d.z));
    }
    return max(lo, 0.0);
}

// Dove il raggio dall'occhio in direzione `rd` entra nel corpo `c` coi piedi in `piedi` (corpo e testa); -1 se
// non lo tocca. `n` riceve la normale.
fn tocca_corpo(c: Corpo, piedi: vec3<f32>, rd: vec3<f32>, n: ptr<function, vec3<f32>>) -> f32 {
    let altezza = c.d.y;
    let r = c.d.z;
    let centro = piedi + vec3<f32>(0.0, altezza * 0.5, 0.0);
    let o = u.occhio.xyz - centro;
    var t = -1.0;
    if (c.d.x < 0.5) {
        // Ellissoide: schiacciato sull'asse y diventa una sfera di raggio r.
        let k = vec3<f32>(1.0, r / max(altezza * 0.5, 1e-6), 1.0);
        t = tocca_sfera(o * k, rd * k, r);
        if (t >= 0.0) {
            *n = normalize((o + rd * t) * k * k);
        }
    } else if (c.d.x < 1.5) {
        t = tocca_cilindro(o, rd, r, altezza * 0.5, n);
    } else if (c.d.x > 2.5) {
        // Capsula: cilindro e due sfere coi centri a ±h; vince il primo in cui si entra.
        let h = max(altezza * 0.5 - r, 0.0);
        t = tocca_cilindro(o, rd, r, h, n);
        for (var i = 0; i < 2; i++) {
            let oc = o - vec3<f32>(0.0, select(-h, h, i == 0), 0.0);
            let ts = tocca_sfera(oc, rd, r);
            if (ts >= 0.0 && (t < 0.0 || ts < t)) {
                t = ts;
                *n = normalize(oc + rd * ts);
            }
        }
    } else {
        t = tocca_scatola(o, rd, vec3<f32>(r, altezza * 0.5, r), n);
    }
    if (c.d.w > 0.0) {
        let ot = u.occhio.xyz - (piedi + vec3<f32>(0.0, c.e.x, 0.0));
        let th = tocca_sfera(ot, rd, c.d.w);
        if (th >= 0.0 && (t < 0.0 || th < t)) {
            t = th;
            *n = normalize(ot + rd * th);
        }
    }
    return t;
}

// Dove cadono i campioni dentro il pixel (in pixel dal centro): 1 nel centro, 2 in diagonale, 4 a griglia ruotata, 8 come lo
// schema standard di Direct3D.
fn campione(n: u32, k: u32) -> vec2<f32> {
    if (n <= 1u) {
        return vec2<f32>(0.0, 0.0);
    }
    if (n <= 2u) {
        return select(vec2<f32>(0.25, 0.25), vec2<f32>(-0.25, -0.25), k == 1u);
    }
    if (n <= 4u) {
        var q = array<vec2<f32>, 4>(
            vec2<f32>(-0.125, -0.375), vec2<f32>(0.375, -0.125), vec2<f32>(0.125, 0.375), vec2<f32>(-0.375, 0.125)
        );
        return q[k];
    }
    var o = array<vec2<f32>, 8>(
        vec2<f32>(1.0, -3.0), vec2<f32>(-1.0, 3.0), vec2<f32>(5.0, 1.0), vec2<f32>(-3.0, -5.0),
        vec2<f32>(-5.0, 5.0), vec2<f32>(-7.0, -1.0), vec2<f32>(3.0, 7.0), vec2<f32>(7.0, -7.0)
    );
    return o[k] / 16.0;
}

// Vero se lungo il raggio rd un altro corpo in campo sta davanti al punto a distanza t. Senza buffer di profondità
// i corpi si disegnano in ordine di indice: un raggio coperto da un corpo più vicino non conta (come per i colpi,
// che vanno al più vicino). Gli slot vuoti hanno raggio 0.
fn coperto_da_altri(indice: u32, rd: vec3<f32>, t: f32) -> bool {
    for (var j = 0u; j < 16u; j = j + 1u) {
        let altro = u.corpi[j];
        if (j == indice || altro.d.z <= 0.0 || f.tempo.x < altro.c.w) {
            continue;
        }
        var na = vec3<f32>(0.0);
        let ta = tocca_corpo(altro, piedi(altro, f.tempo.x * altro.e.y), rd, &na);
        if (ta >= 0.0 && ta < t - 1e-4) {
            return true;
        }
    }
    return false;
}

@fragment
fn fs_corpo(i: UscitaCorpo) -> @location(0) vec4<f32> {
    // Le derivate prima di ogni discard: servono a spostare il raggio dentro il pixel.
    let dx = dpdx(i.mondo);
    let dy = dpdy(i.mondo);
    let c = u.corpi[i.indice];
    var rd = normalize(i.mondo - u.occhio.xyz);
    var n = vec3<f32>(0.0, 1.0, 0.0);
    var t = -1.0;
    // L'antialiasing: più raggi nel pixel; la parte di quelli che toccano il corpo senza un altro corpo davanti è
    // la sua copertura, e il colore viene dal primo. Così dove due corpi si sovrappongono i bordi si sommano giusti.
    let campioni = u32(clamp(u.occhio.w, 1.0, 8.0));
    var coperti = 0u;
    for (var k = 0u; k < campioni; k = k + 1u) {
        let o = campione(campioni, k);
        let rk = normalize(i.mondo + dx * o.x + dy * o.y - u.occhio.xyz);
        var nk = vec3<f32>(0.0, 1.0, 0.0);
        let tk = tocca_corpo(c, i.piedi, rk, &nk);
        if (tk >= 0.0 && !coperto_da_altri(i.indice, rk, tk)) {
            coperti = coperti + 1u;
            if (t < 0.0) {
                t = tk;
                n = nk;
                rd = rk;
            }
        }
    }
    if (coperti == 0u) {
        discard;
    }
    let alfa = f32(coperti) / f32(campioni);
    var stato = 0.0;
    if (f32(i.indice) == f.tempo.y) {
        stato = 1.0 + f.tempo.z;
    }
    let luce = normalize(vec3<f32>(0.35, 0.8, 0.45));
    let diffusa = max(dot(n, luce), 0.0);
    let bordo = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
    let colore = colore_bersaglio(stato);
    let col = colore * (0.38 + 0.62 * diffusa) + mix(colore, vec3<f32>(1.0), 0.6) * bordo * 0.35;
    return vec4<f32>(col * alfa, alfa);
}

// ---------------------------------------------------------------- rettangoli (mirino e tempo)

struct UscitaRett {
    @builtin(position) pos: vec4<f32>,
    @location(0) colore: vec4<f32>,
    @location(1) locale: vec2<f32>,
    // raggio interno, raggio esterno, tipo
    @location(2) anello: vec3<f32>,
    // Per le cifre: dove leggere nell'atlante.
    @location(3) uv: vec2<f32>,
};

@vertex
fn vs_rett(
    @builtin(vertex_index) v: u32,
    @location(0) rett: vec4<f32>,
    @location(1) colore: vec4<f32>,
    @location(2) tipo: f32,
    @location(3) anello: vec2<f32>,
) -> UscitaRett {
    var angoli = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    var larghezza = rett.z;
    if (tipo > 0.5 && tipo < 1.5) {
        // La barra del tempo: la larghezza segue la frazione rimasta, senza riscrivere il buffer.
        larghezza = rett.z * f.schermo.z;
    }
    let p = rett.xy + angoli[v] * vec2<f32>(larghezza, rett.w);
    let c = p / f.schermo.xy * 2.0 - 1.0;
    var o: UscitaRett;
    o.pos = vec4<f32>(c.x, -c.y, 0.0, 1.0);
    o.colore = vec4<f32>(colore.rgb * colore.a, colore.a);
    // Per l'anello: la distanza in pixel dal centro del rettangolo e i due raggi.
    o.locale = (angoli[v] - 0.5) * vec2<f32>(larghezza, rett.w);
    o.anello = vec3<f32>(anello, tipo);
    // Una cifra (tipo 3): anello porta il bordo sinistro e destro della sua cella nell'atlante, da 0 a 1.
    o.uv = vec2<f32>(mix(anello.x, anello.y, angoli[v].x), angoli[v].y);
    return o;
}

@fragment
fn fs_rett(i: UscitaRett) -> @location(0) vec4<f32> {
    // Letto sempre, fuori dai rami: textureSample vuole un flusso uniforme (le derivate per il mipmap).
    let inchiostro = textureSample(atlante, campionatore, i.uv).r;
    if (i.anello.z > 2.5) {
        if (inchiostro <= 0.0) {
            discard;
        }
        return i.colore * inchiostro;
    }
    if (i.anello.z > 1.5) {
        // Anello del mirino a cerchio, con il bordo morbido largo un pixel.
        let d = length(i.locale);
        let a = clamp(d - i.anello.x + 0.5, 0.0, 1.0) * clamp(i.anello.y - d + 0.5, 0.0, 1.0);
        if (a <= 0.0) {
            discard;
        }
        return i.colore * a;
    }
    return i.colore;
}
