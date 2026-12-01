# İlerleme notları

Her aşamanın özeti, VM'de elle denenecek adımlar ve bilinen sorunlar.
Bu ortam Linux olduğu için Windows'ta gerçek çalıştırma yapılamadı; Windows'a
özgü kod `cargo clippy --target x86_64-pc-windows-msvc -D warnings` ile
derlenip denetlendi, davranışı ise yalnızca sahte (mock) backend ile test edildi.
**Gerçek sisteme dokunan her şey VM'de doğrulanmalı.**

---

## Aşama 0 — İskelet

Özet ve test listesi ilk raporda verildi (Slint penceresi, gezinme, manifest,
loglama, çeviri, renderer geri düşmesi).

---

## Aşama 1 — sys katmanı, Tweak trait'i, journal, geri yükleme noktası

### Yapılanlar

**`sys/` (yalnızca burada `unsafe` var, her blokta SAFETY açıklaması):**

| Modül | Trait | Windows gerçeklemesi |
|---|---|---|
| `registry.rs` | `RegistryBackend` | `winreg` crate (güvenli sarmalayıcı), her zaman 64-bit görünüm |
| `services.rs` | `ServiceBackend` | SCM API: başlangıç tipi + gecikmeli başlatma, durdur/başlat |
| `tasks.rs` | `TaskBackend` | Görev Zamanlayıcı COM (`ITaskService` → `IRegisteredTask::Enabled`) |
| `power.rs` | `PowerBackend` | `PowerGetActiveScheme/SetActiveScheme/Enumerate/DuplicateScheme/DeleteScheme` |
| `restore.rs` | `RestoreBackend` | `SRSetRestorePointW`, `srclient.dll` yalnızca System32'den çalışma anında yüklenir |
| `acl.rs` | — | Veri klasörünün sahibi Administrators, yazma yalnızca SYSTEM + Administrators |
| `com.rs` | — | Süreç genelinde COM güvenliği (System Restore'un gereksinimi) |
| `mock.rs` | hepsi | Bellek içi sahte sistem, hata enjeksiyonu ile |

Registry değerleri tipleriyle birlikte (`REG_DWORD`, `REG_SZ`, `REG_MULTI_SZ`…,
bilinmeyen tipler bayt bayt) saklanır ve aynen geri yazılır.

**`Tweak` trait'i (`tweak.rs`)** — proje belgesindeki taslaktan iki bilinçli farkla:
1. `is_supported(&OsInfo) -> bool` yerine `support(&OsInfo) -> Support`:
   desteklenmiyorsa **gerekçe** (çeviri anahtarı) döner; UI bunu gri kartta gösterecek (§4.8).
2. `revert` metodu yok. Her değişiklik `Transaction` üzerinden yapılıyor ve
   önceki değer önce journal'a yazılıyor; geri alma journal'dan **genel olarak**
   yapılıyor. Böylece bir tweak geri almayı "unutamaz" veya yanlış yazamaz.
   `apply(&self, tx: &mut Transaction)` imzası da buna göre.

**Journal (`journal.rs`)** — her uygulama `%ProgramData%\PwR-OptiCore\journal\<id>.json`:
- **Önce kayıt:** değişiklik (önceki + yeni değer) diske yazılır ve `fsync`
  edilir, ancak ondan sonra sisteme dokunulur. Yazılamazsa değişiklik yapılmaz (testli).
- **Atomiklik:** tweak yarıda hata alırsa o ana kadarki değişiklikler ters
  sırayla geri alınır, kayıt `rolled_back` olur (testli).
- **Çökme kurtarma:** açılışta `in_progress` kalmış kayıtlar otomatik geri
  alınır ve kullanıcıya bildirilir (testli; ekran görüntüsünde görülüyor).
- **Kayma tespiti:** biz uyguladıktan sonra başka biri değeri değiştirdiyse
  geri alma yine orijinali yazar ama raporda "değişmiş" olarak işaretler.
- **Tek tek ve toplu geri alma:** `revert_tweak`, `revert_all` (en yeniden eskiye).
- Geri alma kısmen başarısız olursa kayıt "uygulanmış" kalır; tekrar denenebilir
  (geri alma idempotent).
- Zaten istenen durumda olan değerler kaydedilmez/yazılmaz.
- Aynı tweak ikinci kez uygulanamaz (önce geri alınmalı) — böylece "önceki
  değer" asla bizim yazdığımız değer olmaz.
- Servis geri alma: önce başlangıç tipi geri yüklenir, sonra (çalışıyorduysa) servis başlatılır.
- Bozuk journal dosyaları silinmez, raporlanır.

**Geri yükleme noktası (`restore.rs`)** — Microsoft dokümantasyonundan doğrulandı:
- Sistem Koruması kapalıysa çağrı `ERROR_SERVICE_DISABLED` ile başarısız olur → "Kapalı" olarak raporlanır.
- 24 saat sınırında Windows yeni nokta oluşturmaz ama çağrı **başarılı döner** ve
  eski noktanın sıra numarasını verir. Belgelenmiş bir "atlandı" işareti yok;
  bu yüzden son aldığımız sıra numarasını saklıyoruz, artmıyorsa
  "muhtemelen atlandı" diyoruz. **Bu sezgisel yöntem VM'de doğrulanmalı.**
- Hiçbir şey değişmediyse nokta iptal edilir (`CANCELLED_OPERATION`).

**Toplu uygulama (`batch.rs`)** — önce geri yükleme noktası, sonra her tweak
kendi işleminde; biri başarısız olursa yalnız o geri sarılır. Desteklenmeyen
ve zaten uygulanmış tweak'ler atlanır. Her adım bir olay olarak bildirilir
(UI ilerleme çubuğu için).

**Windows sürüm/edisyon tespiti (`os.rs`)** — `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`
(`CurrentBuildNumber`, `UBR`, `EditionID`, `DisplayVersion`/`ReleaseId`).
Windows 11, `ProductName` hâlâ "Windows 10" dediği için build ≥ 22000 ile tespit ediliyor.

**Güvenlik sertleştirmesi:** Uygulama yönetici olarak journal'ı okuyup
sisteme geri yazdığı için, standart kullanıcının journal'ı değiştirebilmesi
yetki yükseltme açığı olurdu. Açılışta veri klasörü:
- sembolik bağlantı/junction ise reddedilir,
- sahibi Administrators yapılır, DACL korumalı: SYSTEM ve Administrators tam, Users yalnızca okuma.

### Testler
41 test (26 birim + 15 journal entegrasyon). Örnek bir tweak (registry + servis +
görev + güç planı) ile: uygula → durum "uygulandı" → geri al → durum "orijinal",
yarıda hata → tam geri sarma, journal yazılamıyorsa sisteme dokunulmaması,
çökme kurtarma, kayma, yeniden başlatma sonrası diskten geri alma, Nihai
Performans planı çoğaltma/silme, toplu uygulama.

### VM test listesi
Bu aşamada arayüzden tetiklenen bir tweak yok; aşağıdakiler ileriki aşamalar için temel:
1. İlk açılıştan sonra `C:\ProgramData\PwR-OptiCore` → Özellikler → Güvenlik:
   sahibi **Administrators**, devralma kapalı, SYSTEM/Administrators tam denetim,
   Users yalnızca okuma ve yürütme. Alt klasörler (`logs`, `journal`) aynı izinleri devralmış olmalı.
2. Standart (yönetici olmayan) bir kullanıcıyla `C:\ProgramData\PwR-OptiCore\journal`
   içine dosya oluşturmayı deneyin → "Erişim engellendi" olmalı.
3. Uygulamayı ilk kez açmadan önce standart kullanıcıyla `C:\ProgramData\PwR-OptiCore`
   klasörünü elle oluşturun, sonra uygulamayı açın → sahibi yine Administrators'a
   geçmeli (log: `data directory secured`).
4. `mklink /J C:\ProgramData\PwR-OptiCore C:\Temp\x` ile junction oluşturup
   uygulamayı açın → uygulama açılmamalı, hata kutusu "symbolic link or junction" demeli.
5. Log'da `operating system os=Windows 11 Pro 23H2 (22631.xxxx) edition=Pro`
   gibi doğru sürüm/edisyon satırı olmalı (Win10 Home/Pro ve Win11'de deneyin).
6. Log'da `COM security could not be initialised` uyarısı **olmamalı**.

### Bilinen sorunlar / açık noktalar
- **HKCU ve "farklı yönetici hesabı":** standart kullanıcı UAC'de *başka* bir
  yöneticinin şifresini girerse uygulama o yöneticinin HKCU'sunu görür. Kullanıcı
  bazlı tweak'ler (başlangıç, gizlilik) yanlış hesaba uygulanır. Aşama 3'te
  oturum açmış kullanıcıyı tespit edip uyarı göstermeyi planlıyorum.
- 24 saat sınırı tespiti sezgisel (yukarıda).
- COM güvenlik tanımlayıcısı (SDDL) Microsoft'un örneğindeki hesaplara göre kuruldu; System Restore çağrısıyla VM'de doğrulanmalı.
- `winreg` bağımlılığı eklendi (proje belgesinin izin verdiği "kolaylık" crate'i):
  registry için elle yazılmış `unsafe` kod yerine iyi test edilmiş bir sarmalayıcı.

---

## Aşama 2 — Sistem analizi ve metrikler

### Yapılanlar
- **`metrics.rs`**: donanım (işlemci, çekirdek/iş parçacığı, RAM, sistem diski
  SSD/HDD, ekran kartları ve VRAM, pil/AC durumu), anlık kullanım (RAM, CPU,
  işlem sayısı, çalışan servis sayısı) ve **son açılış süresi**.
  - Açılış süresi: `Microsoft-Windows-Diagnostics-Performance/Operational`,
    olay 100'ün `BootTime`, `MainPathBootTime`, `BootPostBootTime` alanları
    (`EvtQuery` + XML). Olay yoksa / günlük okunamıyorsa bu **açıkça** yazılıyor.
  - `Snapshot` yapısı Aşama 6'daki önce/sonra raporu için serileştirilebilir.
- **Önerilen profil** (şeffaf kurallar, gerekçeleriyle gösteriliyor):
  - RAM < 8 GB *veya* sistem diski HDD *veya* ≤ 4 iş parçacığı → **Düşük donanım**
  - değilse ve ≥ 2 GB ayrılmış belleği olan harici ekran kartı varsa → **Oyun / Performans**
  - aksi halde → **Dengeli**. Gizlilik bir tercih olduğu için donanımdan önerilmez.
- **Arka plan iş parçacığı** (`worker.rs`): ölçüm (~0,5 sn CPU örneklemesi) UI'yi bloklamıyor; "Yeniden ölç" düğmesi ve dönen gösterge var.
- Sayılar dile göre biçimleniyor (`7,9 GB` / `7.9 GB`, `%12` / `12%`).
- Dil değişince Genel Bakış yeniden ölçmeden yeni dilde çiziliyor.
- Yeni bağımlılık: **`sysinfo`** (proje belgesinde belirtilen; `system`, `disk`, `gpu` özellikleri).

### VM test listesi
1. Uygulama açılınca Genel Bakış ~1 sn içinde dolmalı; pencere bu sırada donmamalı.
2. Windows satırı: `Windows 11 Pro 23H2 (22631.xxxx)` gibi — **Win11'de "Windows 10" yazmamalı.** Win10 Home'da "Home" ile ilgili bilgi `winver` ile tutmalı.
3. İşlemci, çekirdek/iş parçacığı, RAM, disk türü (SSD/HDD) ve ekran kartı Görev Yöneticisi → Performans sekmesiyle karşılaştırın. VM'de ekran kartı "Microsoft Basic Display Adapter" / VMware SVGA vb. görünebilir.
4. Cihaz: VM'de genelde "Masaüstü (pil yok)". Mümkünse bir dizüstünde pil yüzdesi ve "prize takılı/pilde" doğru olmalı.
5. Çalışan servis sayısı: PowerShell'de `(Get-Service | ? Status -eq Running).Count` ile yakın olmalı (sürücüler hariç tutulduğu için birkaç fark olabilir).
6. Son açılış süresi: VM'yi yeniden başlatıp ~5-10 dk bekleyin; Olay Görüntüleyicisi → Uygulamalar ve Hizmet Günlükleri → Microsoft → Windows → Diagnostics-Performance → Operational → olay 100'deki "Önyükleme Süresi" ile aynı olmalı. Günlük boşsa "Kullanılamıyor" açıklaması görünmeli.
7. "Yeniden ölç" çalışmalı; Ayarlar'dan dili değiştirip Genel Bakış'a dönünce metinler yeni dilde olmalı.

### Bilinen sorunlar
- Başlangıç öğesi sayısı Aşama 3'te bağlanacak (şimdilik "Sonraki bir sürümde").
- Dizüstü tespiti pil varlığına dayanıyor; USB UPS bağlı masaüstü "taşınabilir" görünebilir.
- "Harici ekran kartı" eşiği (≥ 2 GB ayrılmış bellek) bir sezgi; sınırda kalan kartlar yanlış sınıflanabilir.
- Olay 100'ün alan adları Microsoft'un yayımlanmış şemasından değil, olayın bilinen içeriğinden alındı → VM'de doğrulanmalı (madde 6).
