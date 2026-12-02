# PwR OptiCore — Proje Talimatları

> Uygulama adı: **PwR OptiCore**. Kodda ve arayüzde ad tek bir sabitten okunur.

## 1. Proje amacı

Windows 10/11 için hafif, güvenilir ve **gerçekten işe yarayan** bir sistem optimizasyon aracı. Hedef kitle herkes: oyuncular, eski/düşük donanımlı PC kullanıcıları ve gizliliğe önem verenler.

Temel felsefe:
1. **Ölç, sonra uygula.** Her optimizasyonun etkisi önce/sonra rakamlarla gösterilir.
2. **Her şey geri alınabilir.** Hiçbir değişiklik, eski değeri kaydedilmeden yapılmaz.
3. **Şeffaflık.** Her ayar ne yaptığını, risk seviyesini ve neyi bozabileceğini açıkça yazar.
4. **Plasebo yok.** Etkisi kanıtlanmamış "optimizasyonlar" uygulamaya girmez (bkz. §7).
5. **Uygulamanın kendisi hafif olmalı.** Boşta düşük RAM/CPU, hızlı açılış, eski donanımda sorunsuz çalışma.

## 2. Teknoloji yığını

- **Dil:** Rust (stable, 2021 edition veya üstü)
- **Hedef:** `x86_64-pc-windows-msvc`, Windows 10 (1607+) ve Windows 11
- **GUI:** Slint, `fluent` stili ile (açık/koyu tema desteği)
  - Eski/zayıf GPU'larda ve OpenGL sorunu olan sistemlerde çalışabilmesi için **yazılım renderer'a otomatik geri düşme** sağlanmalı. Slint dokümantasyonundan güncel backend/renderer seçeneklerini kontrol et.
- **Windows API:** `windows` crate (windows-rs). Gerekirse kolaylık için `winreg`.
- **Sistem bilgisi:** `sysinfo`
- **Serileştirme:** `serde` + `serde_json`
- **Loglama:** `tracing` + dosyaya yazan subscriber
- **Hata yönetimi:** kütüphane tarafında `thiserror`, uygulama tarafında `anyhow`
- **Manifest:** Yönetici yetkisi (`requireAdministrator`) ve DPI farkındalığı içeren bir uygulama manifesti `.exe`'ye gömülmeli (`embed-resource` veya `winres` benzeri bir crate ile).

Bağımlılıkları minimumda tut. Her yeni crate eklerken neden gerektiğini commit mesajında belirt.

## 3. Mimari

Cargo workspace:

```
pwr-opticore/
├── Cargo.toml              # workspace
├── docs/PROJE.md
├── crates/
│   ├── opticore-core/      # tüm iş mantığı, UI bağımlılığı YOK
│   │   ├── src/
│   │   │   ├── tweak.rs        # Tweak trait'i ve ortak tipler
│   │   │   ├── journal.rs      # değişiklik günlüğü + geri alma
│   │   │   ├── restore.rs      # sistem geri yükleme noktası
│   │   │   ├── metrics.rs      # ölçüm ve önce/sonra raporu
│   │   │   ├── profiles.rs     # Dengeli / Oyun / Düşük donanım / Gizlilik
│   │   │   ├── sys/            # Windows API sarmalayıcıları (registry, services, tasks, power)
│   │   │   └── tweaks/         # her optimizasyon ayrı dosyada
│   │   └── tests/
│   └── opticore-app/       # Slint arayüzü
│       ├── ui/             # .slint dosyaları
│       ├── build.rs
│       └── src/main.rs
└── docs/
    └── TWEAKS.md           # her tweak'in teknik açıklaması ve kaynakları
```

### Tweak trait'i (çekirdek kavram)

Her optimizasyon aynı arayüzü uygular. Taslak:

```rust
pub enum Risk { Low, Medium, High }
pub enum Category { Startup, Power, Performance, Visual, Privacy, Cleanup }

pub trait Tweak {
    fn id(&self) -> &'static str;              // kalıcı, benzersiz kimlik
    fn name(&self) -> String;                   // yerelleştirilmiş
    fn description(&self) -> String;            // ne yapar, neyi bozabilir
    fn category(&self) -> Category;
    fn risk(&self) -> Risk;
    fn profiles(&self) -> &[ProfileId];         // hangi profillerde önerilir
    fn is_supported(&self, os: &OsInfo) -> bool; // Windows sürümü/edisyonu kontrolü
    fn status(&self) -> Result<TweakStatus>;    // şu an uygulanmış mı?
    fn apply(&self, journal: &mut Journal) -> Result<()>;
    fn revert(&self, journal: &Journal) -> Result<()>;
}
```

- `sys/` katmanı trait'ler arkasında soyutlanmalı (ör. `RegistryBackend`). Testlerde sahte (mock) backend kullanılarak tweak'ler gerçek sisteme dokunmadan test edilebilmeli.
- UI, core'u yalnızca public API üzerinden kullanır. İş mantığı UI dosyalarına sızmaz.
- Uzun süren işlemler (ölçüm, temizlik, uygulama) UI thread'ini bloklamaz. Ayrı thread'de çalışır, ilerleme UI'a iletilir.

## 4. Güvenlik ve geri alma kuralları (ZORUNLU)

1. **Journal:** Her `apply` işlemi, değiştirdiği her değerin **önceki halini** (registry değeri + tipi ya da yokluğu, servis başlangıç tipi, görev durumu vb.) `%ProgramData%\PwR-OptiCore\journal\` altına JSON olarak kaydeder. **Önce kayıt, sonra değişiklik.** Kayıt yazılamazsa değişiklik yapılmaz.
2. **Atomiklik:** Bir tweak birden fazla değer değiştiriyorsa ve yarıda hata alırsa, o ana kadar yaptığı değişiklikleri otomatik geri alır.
3. **Geri yükleme noktası:** Toplu uygulama öncesi sistem geri yükleme noktası oluşturmayı dene. Windows varsayılan olarak 24 saatte bir nokta oluşturulmasına izin verir ve Sistem Koruması kapalı olabilir. Bu durumları algıla ve kullanıcıya açıkça bildir. **Asıl güvence journal'dır**, geri yükleme noktası ek katmandır.
4. **Tek tıkla geri alma:** "Tüm değişiklikleri geri al" ve tweak bazında geri alma olmalı.
5. **Onay:** Orta/Yüksek riskli tweak'ler uygulanmadan önce kullanıcıya ne olacağını gösteren bir onay ekranı çıkar.
6. **Ağ erişimi yalnızca güncelleme denetimidir.** Telemetri ve analitik yok. Açılışta (kapatılabilir) ve Ayarlar'dan GitHub'daki herkese açık sürüm listesi okunur; yeni sürüm bildirilir, indirme/kurulum kullanıcı onayı olmadan yapılmaz.
7. **Dokunulmayacaklar:** Windows Update, Windows Defender/Güvenlik Merkezi, güvenlik duvarı, UAC, sürücü imzalama, hosts dosyası, sistem dosyaları (`System32` içindeki dosyaların silinmesi/değiştirilmesi). Bunları kapatan veya zayıflatan hiçbir özellik eklenmez.
8. Her tweak'in `is_supported` kontrolü, Windows sürümüne ve **edisyonuna** (Home/Pro/Enterprise) bakar. Desteklenmeyen tweak UI'da gri ve gerekçesiyle gösterilir.

## 5. Özellikler

### MVP (sürüm 0.1)

**Sistem analizi (ana ekran)**
- CPU, RAM, disk (SSD/HDD), GPU, Windows sürümü/edisyonu, dizüstü/masaüstü ve pil durumu
- Boşta RAM/CPU kullanımı, çalışan işlem ve servis sayısı, başlangıç öğesi sayısı
- Son açılış süresi (Olay Günlüğü: `Microsoft-Windows-Diagnostics-Performance/Operational`, Event ID 100. Yoksa bunu belirt.)
- Bu verilere göre **önerilen profil**

**Başlangıç yöneticisi**
- Kaynaklar: `HKCU`/`HKLM` `...\CurrentVersion\Run` anahtarları, kullanıcı ve ortak Başlangıç klasörleri
- Devre dışı bırakma, Görev Yöneticisi'nin kullandığı yöntemle (`...\Explorer\StartupApproved\...`) yapılır, kayıt silinmez. Böylece Görev Yöneticisi ile uyumlu ve geri alınabilir olur.
- Her öğe için yayıncı, dosya yolu ve tahmini etki

**Güç ve performans**
- Güç planı seçimi (Dengeli / Yüksek Performans / Nihai Performans). Nihai Performans planı yoksa çoğaltılarak eklenebilir.
- Dizüstünde pil kullanımı sırasında yüksek performans planı için uyarı
- Oyun Modu açma/kapama
- Görsel efektleri "en iyi performans" veya özel bir dengeye ayarlama (düşük donanım profili)

**Temizlik**
- Kullanıcı `%TEMP%`, `C:\Windows\Temp`, küçük resim önbelleği vb.
- Silmeden önce toplam boyut gösterilir, kullanıcı onaylar. Kilitli dosyalar sessizce atlanır ve sayısı raporlanır.
- Temizlik geri alınamaz; UI bunu açıkça belirtir.

**Gizlilik menüsü (isteğe bağlı, varsayılan kapalı)**
Her madde ayrı ayrı seçilebilir:
- Reklam kimliği
- Uyarlanmış deneyimler (tailored experiences)
- Etkinlik geçmişi
- Telemetri seviyesi politikası (`AllowTelemetry`). **Not:** Home/Pro'da en düşük etkili seviye "Gerekli"dir (1); 0 yalnızca Enterprise/Education'da geçerlidir. UI bunu dürüstçe göstermeli.
- `DiagTrack` (Bağlı Kullanıcı Deneyimleri ve Telemetri) servisi
- Telemetri ile ilgili zamanlanmış görevler (Application Experience, Customer Experience Improvement Program gibi)

Her biri için kullanılan registry yollarını, servis/görev adlarını Windows sürümüne göre doğrula ve `docs/TWEAKS.md`'ye kaynaklarıyla yaz.

**Profiller**
- Dengeli (varsayılan, yalnızca düşük riskli tweak'ler)
- Oyun / Performans
- Düşük donanım
- Gizlilik
- Profil seçmek tweak'leri **önerir**; kullanıcı listeyi görüp düzenledikten sonra uygular.

**Önce/sonra raporu**
- Uygulamadan önce ölçüm alınır. Kullanıcı yeniden başlattıktan sonra tekrar ölçülür ve fark gösterilir (açılış süresi, boşta RAM, başlangıç öğesi ve servis sayısı).

### Sonraki sürümler (şimdilik YAPMA)
- Servis optimizasyonu (riskli; ayrıntılı whitelist ve uyumluluk testleri gerekir)
- Bloatware/önceden yüklü uygulama kaldırma
- Zamanlanmış otomatik bakım
- Komut satırı arayüzü (CLI)
- Dışa/içe aktarılabilir profil dosyaları

## 6. Arayüz

- Fluent tarzı, sade ve anlaşılır. Sol tarafta gezinme: Genel Bakış, Başlangıç, Performans, Temizlik, Gizlilik, Geri Al, Ayarlar.
- Her tweak bir kart: ad, kısa açıklama, risk rozeti (yeşil/sarı/kırmızı), durum, aç/kapa.
- Teknik olmayan kullanıcılar için sade açıklamalar; "Ayrıntılar" altında teknik bilgi (registry yolu vb.).
- **Dil:** Türkçe ve İngilizce. Tüm metinler çeviri dosyalarından gelir, kodda sabit metin yok. Varsayılan, sistem diline göre seçilir.
- Açık/koyu tema, sistem temasını takip eder.
- Yüksek DPI ve klavyeyle gezinme desteği.

## 7. Eklenmeyecek özellikler (plasebo veya zararlı)

- "RAM temizleyici" / bellek boşaltma (Windows boş RAM'i önbellek olarak kullanır; zorla boşaltmak yavaşlatır)
- Registry temizleyici
- "İnternet hızlandırıcı" / TCP ince ayar paketleri
- Prefetch/Superfetch klasörünü silme
- Sayfa dosyasını kapatma
- Windows Update, Defender veya güvenlik özelliklerini kapatma

Bunlardan biri istenirse, uygulamak yerine neden eklenmediğini açıkla.

## 8. Kodlama standartları

- `cargo fmt` ve `cargo clippy -- -D warnings` temiz geçmeli.
- `unsafe` yalnızca `sys/` katmanında, Windows API çağrıları için kullanılır ve her blokta neden güvenli olduğu yorumla açıklanır.
- `unwrap()`/`expect()` üretim kodunda kullanılmaz (testler hariç).
- Her tweak için en az: `apply` → `status` uygulanmış → `revert` → `status` orijinal durumda testi (mock backend ile).
- Tüm sistem değişiklikleri `tracing` ile loglanır: ne, nereye, eski değer, yeni değer.
- Kod yorumları ve commit mesajları İngilizce, kullanıcıya görünen metinler çeviri dosyalarında.

## 9. Çalışma şekli

Projeyi aşamalar halinde geliştir. **Her aşamanın sonunda dur**, neyin yapıldığını, nasıl test edileceğini ve bilinen sorunları özetle, onayımı bekle.

1. **Aşama 0:** Workspace iskeleti, Slint penceresi (fluent stil, gezinme), manifest, loglama, çeviri altyapısı. Proje derlenip boş arayüz açılmalı.
2. **Aşama 1:** `sys/` soyutlamaları (registry, servisler, görevler, güç), `Tweak` trait'i, journal ve geri alma, geri yükleme noktası. Mock backend ile testler.
3. **Aşama 2:** Sistem analizi ekranı ve metrikler.
4. **Aşama 3:** Başlangıç yöneticisi ve temizlik.
5. **Aşama 4:** Güç/performans ve görsel efekt tweak'leri.
6. **Aşama 5:** Gizlilik menüsü.
7. **Aşama 6:** Profiller, önce/sonra raporu, son cilalama.

Gerçek sistem testleri sanal makinede (snapshot alınmış Windows 10 ve Windows 11 VM) yapılacak. Bu yüzden her aşama sonunda, VM'de elle denenecek adımları içeren kısa bir **test listesi** ver.

Emin olmadığın bir Windows davranışında (registry yolu, sürüm farkı, edisyon kısıtlaması) tahmin yürütme; belirt ve dokümantasyonla doğrula.
