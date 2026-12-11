import { useSyncExternalStore } from 'react'

export const mobbingLanguages = {
  en: 'English',
  fr: 'Français',
  de: 'Deutsch',
  es: 'Español',
  it: 'Italiano',
  pl: 'Polski',
  cs: 'Čeština',
  tr: 'Türkçe',
} as const

const languages = Object.keys(mobbingLanguages) as (keyof typeof mobbingLanguages)[]
const storageKey = 'nosvibebot.mobbing.language'

function readPreference() {
  try {
    const saved = localStorage.getItem(storageKey)
    return languages.find((language) => language === saved) ?? 'auto'
  } catch {
    return 'auto'
  }
}

function subscribe(notify: () => void) {
  const storageChanged = (event: StorageEvent) => {
    if (event.key === storageKey || event.key === null) notify()
  }
  window.addEventListener('storage', storageChanged)
  window.addEventListener(storageKey, notify)
  return () => {
    window.removeEventListener('storage', storageChanged)
    window.removeEventListener(storageKey, notify)
  }
}

export function useMobbingLanguage() {
  return useSyncExternalStore(subscribe, readPreference)
}

export function setMobbingLanguage(value: string) {
  if (value === 'auto') localStorage.removeItem(storageKey)
  else if (languages.some((language) => language === value)) localStorage.setItem(storageKey, value)
  window.dispatchEvent(new Event(storageKey))
}

// EN, FR, DE, ES, IT, PL, CS, TR
const labels = {
  stats: [
    'Mobbing statistics',
    'Statistiques de mobbing',
    'Mobbing-Statistik',
    'Estadísticas de mobbing',
    'Statistiche di mobbing',
    'Statystyki mobbingu',
    'Statistiky mobbingu',
    'Mobbing istatistikleri',
  ],
  contribution: ['Contribution', 'Contribution', 'Beitrag', 'Contribución', 'Contributo', 'Udział', 'Podíl', 'Katkı'],
  clear: ['Clear', 'Effacer', 'Leeren', 'Limpiar', 'Svuota', 'Wyczyść', 'Vymazat', 'Temizle'],
  character: ['Character', 'Personnage', 'Charakter', 'Personaje', 'Personaggio', 'Postać', 'Postava', 'Karakter'],
  loading: ['Loading…', 'Chargement…', 'Lädt…', 'Cargando…', 'Caricamento…', 'Wczytywanie…', 'Načítání…', 'Yükleniyor…'],
  missing: [
    'No connected character',
    'Aucun personnage connecté',
    'Kein Charakter verbunden',
    'Ningún personaje conectado',
    'Nessun personaggio connesso',
    'Brak połączonej postaci',
    'Žádná připojená postava',
    'Bağlı karakter yok',
  ],
  pin: [
    'Keep on top',
    'Garder au premier plan',
    'Im Vordergrund halten',
    'Mantener encima',
    'Tieni in primo piano',
    'Zawsze na wierzchu',
    'Vždy navrchu',
    'Her zaman üstte',
  ],
  start: ['Start', 'Démarrer', 'Starten', 'Iniciar', 'Avvia', 'Rozpocznij', 'Spustit', 'Başlat'],
  pause: ['Pause', 'Pause', 'Pause', 'Pausar', 'Pausa', 'Wstrzymaj', 'Pozastavit', 'Duraklat'],
  resume: ['Resume', 'Reprendre', 'Fortsetzen', 'Reanudar', 'Riprendi', 'Wznów', 'Pokračovat', 'Sürdür'],
  reset: ['Reset', 'Réinitialiser', 'Zurücksetzen', 'Restablecer', 'Azzera', 'Resetuj', 'Vynulovat', 'Sıfırla'],
  ready: ['Ready', 'Prêt', 'Bereit', 'Listo', 'Pronto', 'Gotowe', 'Připraveno', 'Hazır'],
  recording: ['Recording', 'En cours', 'Läuft', 'En curso', 'In corso', 'W toku', 'Probíhá', 'Kaydediliyor'],
  paused: ['Paused', 'En pause', 'Pausiert', 'En pausa', 'In pausa', 'Wstrzymano', 'Pozastaveno', 'Duraklatıldı'],
  hit: [
    'Hit by you',
    'Touché par toi',
    'Von dir getroffen',
    'Golpeado por ti',
    'Colpito da te',
    'Trafiony przez ciebie',
    'Tvůj zásah',
    'Vurduğun canavar',
  ],
  qualified: [
    '11% of max HP reached',
    '11 % des PV max atteints',
    '11 % der max. HP erreicht',
    '11 % de PV máx. alcanzado',
    '11% dei PS max raggiunto',
    'Osiągnięto 11% maks. PŻ',
    'Dosaženo 11 % max. HP',
    'Azami CP’nin %11’i aşıldı',
  ],
  monster: ['Monster', 'Monstre', 'Monster', 'Monstruo', 'Mostro', 'Potwór', 'Příšera', 'Canavar'],
  item: ['Item', 'Objet', 'Gegenstand', 'Objeto', 'Oggetto', 'Przedmiot', 'Předmět', 'Eşya'],
  defeated: ['Defeated', 'Vaincu', 'Besiegt', 'Derrotado', 'Sconfitto', 'Pokonany', 'Poraženo', 'Yenildi'],
  noHits: [
    'No monster hit yet',
    'Aucun monstre touché',
    'Noch kein Monster getroffen',
    'Ningún monstruo golpeado',
    'Nessun mostro colpito',
    'Nie trafiono żadnego potwora',
    'Zatím žádný zásah',
    'Henüz canavar vurulmadı',
  ],
  kills: [
    'Monster kills',
    'Monstres tués',
    'Besiegte Monster',
    'Monstruos derrotados',
    'Mostri sconfitti',
    'Pokonane potwory',
    'Zabité příšery',
    'Öldürülen canavarlar',
  ],
  ownGroup: ['You / group', 'Toi / groupe', 'Du / Gruppe', 'Tú / grupo', 'Tu / gruppo', 'Ty / grupa', 'Ty / skupina', 'Sen / grup'],
  groupPending: [
    'Group totals start when membership is received.',
    'Le total du groupe démarre au relevé des membres.',
    'Gruppenzählung beginnt nach Erhalt der Mitglieder.',
    'El total del grupo empieza al recibir sus miembros.',
    'Il totale del gruppo parte alla ricezione dei membri.',
    'Zliczanie grupy zaczyna się po odczytaniu składu.',
    'Skupina se počítá po načtení členů.',
    'Grup toplamı üyeler alınınca başlar.',
  ],
  loot: ['Loot', 'Butin', 'Beute', 'Botín', 'Bottino', 'Łup', 'Kořist', 'Ganimet'],
  pickupDrop: [
    'Picked up / dropped',
    'Ramassés / tombés',
    'Aufgehoben / gefallen',
    'Recogidos / caídos',
    'Raccolti / caduti',
    'Podniesione / upuszczone',
    'Sebráno / upuštěno',
    'Toplanan / düşen',
  ],
  experience: ['Experience', 'Expérience', 'Erfahrung', 'Experiencia', 'Esperienza', 'Doświadczenie', 'Zkušenosti', 'Deneyim'],
  combat: ['Combat', 'Combat', 'Kampf', 'Combate', 'Combattimento', 'Walka', 'Boj', 'Savaş'],
  job: ['Job / SP', 'Métier / SP', 'Job / SP', 'Profesión / SP', 'Lavoro / SP', 'Profesja / SP', 'Povolání / SP', 'Meslek / SP'],
  hero: ['Heroic', 'Héroïque', 'Heldenstufe', 'Heroica', 'Eroica', 'Bohaterskie', 'Hrdinské', 'Kahramanlık'],
  initial: ['Start', 'Départ', 'Start', 'Inicio', 'Inizio', 'Początek', 'Začátek', 'Başlangıç'],
  current: ['Current', 'Actuel', 'Aktuell', 'Actual', 'Attuale', 'Obecnie', 'Aktuální', 'Güncel'],
  gained: ['XP gained', 'EXP gagnée', 'Erhaltene EP', 'EXP ganada', 'EXP ottenuta', 'Zdobyte PD', 'Získané ZK', 'Kazanılan TP'],
  noXp: [
    'Waiting for experience data',
    'En attente des données d’EXP',
    'Warte auf Erfahrungsdaten',
    'Esperando datos de experiencia',
    'In attesa dei dati esperienza',
    'Oczekiwanie na dane doświadczenia',
    'Čeká se na údaje o zkušenostech',
    'Deneyim verisi bekleniyor',
  ],
  consumables: [
    'Consumables',
    'Consommables',
    'Verbrauchsgegenstände',
    'Consumibles',
    'Consumabili',
    'Przedmioty zużywalne',
    'Spotřební předměty',
    'Tüketilebilirler',
  ],
  renewHint: [
    'Use the item manually once. It is reused when its effect ends.',
    'Utilise l’objet une première fois. Il est réutilisé à la fin de son effet.',
    'Benutze den Gegenstand einmal manuell. Er wird nach Effektende erneut benutzt.',
    'Usa el objeto una vez. Se volverá a usar al terminar su efecto.',
    'Usa l’oggetto una volta. Verrà riutilizzato al termine dell’effetto.',
    'Użyj przedmiotu raz. Zostanie użyty ponownie po wygaśnięciu efektu.',
    'Použij předmět jednou ručně. Po vypršení účinku se použije znovu.',
    'Eşyayı bir kez kullan. Etkisi bitince tekrar kullanılır.',
  ],
  used: ['Used', 'Utilisés', 'Verbraucht', 'Usados', 'Usati', 'Użyto', 'Použito', 'Kullanılan'],
  close: ['Close', 'Fermer', 'Schließen', 'Cerrar', 'Chiudi', 'Zamknij', 'Zavřít', 'Kapat'],
  empty: ['Nothing recorded', 'Aucun relevé', 'Keine Daten', 'Sin registros', 'Nessun dato', 'Brak danych', 'Žádné záznamy', 'Kayıt yok'],
  lost: [
    'Packets missed',
    'Paquets manqués',
    'Fehlende Pakete',
    'Paquetes perdidos',
    'Pacchetti persi',
    'Utracone pakiety',
    'Ztracené pakety',
    'Kaçırılan paketler',
  ],
  damage: ['Damage', 'Dégâts', 'Schaden', 'Daño', 'Danni', 'Obrażenia', 'Poškození', 'Hasar'],
  time: ['Session time', 'Durée', 'Dauer', 'Duración', 'Durata', 'Czas sesji', 'Doba relace', 'Oturum süresi'],
} satisfies Record<string, readonly [string, string, string, string, string, string, string, string]>

export function mobbingText(preference: ReturnType<typeof readPreference>, detected = navigator.language) {
  const locale = detected.split('-')[0]?.toLowerCase()
  const language = preference === 'auto' ? (languages.find((code) => code === locale) ?? 'en') : preference
  const column = languages.indexOf(language)
  return {
    language,
    t: (key: keyof typeof labels) => labels[key][column]!,
    number: new Intl.NumberFormat(language),
    percent: new Intl.NumberFormat(language, { style: 'percent', minimumFractionDigits: 2, maximumFractionDigits: 2 }),
  }
}
