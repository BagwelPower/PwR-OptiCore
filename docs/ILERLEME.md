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

---

## Aşama 3 — Başlangıç yöneticisi ve temizlik

### Yapılanlar
**Başlangıç yöneticisi** (`startup.rs`, Başlangıç sayfası):
- Kaynaklar: HKCU/HKLM `Run`, HKLM `WOW6432Node\...\Run`, kullanıcı ve ortak Başlangıç klasörleri (`.lnk` hedefleri çözülüyor).
- Her öğe: ad, **yayıncı** (exe'nin sürüm bilgisindeki CompanyName), kaynak, komut/yol, **etki**.
- **Etki** tahmin değil: Windows'un "bu uygulama açılışı yavaşlattı" kaydı (Diagnostics-Performance olay 101) varsa süreleriyle gösteriliyor; yoksa "kaydedilmiş bir yavaşlatma yok" yazıyor. Görev Yöneticisi'nin "başlangıç etkisi" puanının API'si yok.
- Kapatma/açma Görev Yöneticisi yöntemiyle (`StartupApproved`), journal üzerinden. Run değeri ve kısayol **hiç değiştirilmiyor** (testli).
- Bizim kapattığımız bir öğeyi tekrar açmak journal kaydını geri alıyor → orijinal değer bayt bayt geri geliyor.
- **Windows Güvenliği** öğesi (`SecurityHealthSystray`) gösteriliyor ama değiştirilemiyor (§4.7).
- ⚠ `StartupApproved` ikili biçimi Microsoft tarafından **belgelenmemiş**; bağımsız kaynaklara dayanıyor (bkz. `docs/TWEAKS.md`). VM'de Görev Yöneticisi ile karşılaştırılmalı.

**Temizlik** (`cleanup.rs`, Temizlik sayfası):
- Kullanıcı Temp, Windows Temp, küçük resim önbelleği (`thumbcache_*.db`), Windows hata raporları.
- Önce tarama ve boyut gösterimi; "Temizle…" → **onay penceresi** ("geri alınamaz") → silme → sonuç ("X dosya silindi, Y kullanımda olduğu için atlandı").
- Güvenlik: yollar Known Folder'dan (ortam değişkeninden değil); kök klasör adı beklenen değilse ya da bağlantıysa reddediliyor; bağlantı/junction asla izlenmiyor ve silinmiyor; Temp'te yalnızca 24 saattir değişmemiş dosyalar; taramadan sonra değişen dosya silinmiyor. Hepsi testli.

**Geri Al sayfası**: uygulanmış tüm değişiklikler (ne zaman, kaç değişiklik, "Ayrıntılar"da teknik dökum: `HKCU\...\X: (yok) -> REG_BINARY 12 bytes`), tek tek "Geri al" ve onaylı "Tüm değişiklikleri geri al". Kayma (biz değiştirdikten sonra başka biri değiştirdiyse) mesajda belirtiliyor.

**Genel**:
- Ortak onay penceresi (`Dialog`), Aşama 4+'daki orta/yüksek riskli tweak onayları için de kullanılacak.
- Arka plan iş parçacığı journal'ın tek sahibi; tüm sistem değişiklikleri sırayla oradan geçiyor.
- **Farklı yönetici uyarısı:** UAC onayını başka bir yönetici verdiyse (ör. standart kullanıcı + yönetici şifresi) üstte uyarı çıkıyor: kullanıcıya özel ayarlar o yönetici hesabına uygulanır.
- Genel Bakış'taki "Başlangıç öğesi" sayısı artık dolu (etkin olanlar).

### VM test listesi
1. Başlangıç sayfası, Görev Yöneticisi → Başlangıç sekmesindeki listeyle aynı öğeleri göstermeli (UWP/Store uygulamaları hariç — bunlar bu sürümde yok). Yayıncılar doğru olmalı.
2. Bir öğeyi (ör. OneDrive) kapatın → Görev Yöneticisi'ni yeniden açın: **"Devre dışı"** görünmeli. `regedit` ile `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` içindeki değerin **değişmediğini** doğrulayın.
3. Yeniden başlatın → öğe başlamamalı. Uygulamadan tekrar açın → `StartupApproved\Run` içindeki değer, kapatmadan önceki haline dönmeli (önceden yoksa silinmiş olmalı).
4. Görev Yöneticisi'nden bir öğeyi kapatın, uygulamada "Yenile" → kapalı görünmeli. Uygulamadan açın → Görev Yöneticisi'nde "Etkin" görünmeli. Geri Al sayfasından geri alın → yine "Devre dışı".
5. Win11'de Görev Yöneticisi'nin kapattığı bir öğenin `StartupApproved` değerinin ilk baytı ve son 8 baytı (zaman damgası?) not edilsin — bizim yazdığımızla aynı biçimde olmalı.
6. Windows Güvenliği öğesinin anahtarı gri olmalı.
7. Bir uygulama açılışı yavaşlattıysa (Olay Görüntüleyicisi → Diagnostics-Performance → olay 101) o öğede süre görünmeli.
8. Temizlik: tara → boyutlar; "Temizle…" → onay; sonra sonuç mesajı. Açık bir Word/Not Defteri dosyasının geçici dosyası "kullanımda" sayılmalı. `C:\Windows\Temp` taranabilmeli (yönetici).
9. Standart kullanıcı + yönetici şifresiyle UAC onayı → üstte "farklı hesap" uyarısı çıkmalı.
10. Geri Al: birkaç değişiklik yapıp "Tüm değişiklikleri geri al" → onay → hepsi geri gelmeli, liste boşalmalı.

### Bilinen sorunlar
- Store (UWP) uygulamalarının başlangıç görevleri (`StartupTask`) listelenmiyor.
- Zamanlanmış görevlerden ve servislerden başlayan programlar bu ekranın kapsamı dışında (servisler §5'te sonraki sürüme bırakıldı).
- `StartupApproved` biçimi ve olay 101 alanları belgelenmemiş kaynaklara dayanıyor (VM'de doğrulanmalı).
- Farklı yönetici durumunda uyarı veriliyor ama işlemler yine yönetici hesabına uygulanıyor; doğru kullanıcının HKCU'suna yazmak (HKEY_USERS\<SID>) sonraki bir iyileştirme.

---

## Aşama 4 — Güç/performans ve görsel efektler

### Yapılanlar
Beş tweak (hepsi `docs/TWEAKS.md`'de kaynaklarıyla):

| Tweak | Risk | Profil | Mekanizma |
|---|---|---|---|
| Yüksek performans güç planı | Düşük | Oyun | `PowerSetActiveScheme`; gizliyse (Modern Standby dizüstüler) önce kopyalanır |
| Nihai Performans güç planı | **Orta** | — | Gizli şablon `PowerDuplicateScheme` ile kopyalanır, etkinleştirilir; geri alma kopyayı siler. Win10 1803+ |
| Oyun Modu | Düşük | Oyun | `HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled = 1`. Win10 1703+ |
| Animasyonları kapat | Düşük | Düşük donanım | 9 animasyon/solma efekti `SystemParametersInfo` ile; gölgeler, ClearType korunur |
| Görsel efektler: en iyi performans | Düşük | — | Yukarıdakiler + imleç/pencere gölgesi + sürüklerken pencere içeriği; ClearType korunur |

- Görsel efektler registry'ye elle yazılmıyor; Microsoft'un belgelediği `SystemParametersInfoW` (`SPIF_UPDATEINIFILE | SPIF_SENDCHANGE`) ile **anında** uygulanıyor. Her ayarın önceki değeri journal'a yeni bir değişiklik türüyle (`UiEffect`) kaydediliyor. Parametre geçirme biçimi dokümantasyondan doğrulandı.
- **Güç planları birbirini dışlar:** birini açınca uygulamanın açtığı diğeri önce geri alınır; böylece "önceki değer" her zaman kullanıcının orijinal planı kalır (testli).
- **Tweak kartı** (Performans sayfası, Gizlilik'te de kullanılacak): ad, açıklama, renkli risk rozeti (yeşil/sarı/kırmızı), durum, "Ayrıntılar" (teknik bilgi), anahtar. Desteklenmeyen tweak gri ve gerekçesiyle.
- **Orta/yüksek risk onayı (§4.5):** açıklama, risk ve "Değişecekler" listesini gösteren onay penceresi; Vazgeç anahtarı eski konumuna döndürür.
- Windows'ta zaten açık olan (bizim açmadığımız) bir ayar "Windows'ta zaten bu şekilde ayarlı" olarak gösterilir ve anahtar kilitlidir (geri alınacak bir şeyimiz yok).
- Pilli cihazlarda güç planı kartlarında uyarı; pildeyken daha güçlü uyarı.
- Testler: her tweak için uygula → "uygulandı" → geri al → orijinal durum (§8); gizli Yüksek performans planının oluşturulup silinmesi; güç planı dışlaması; eski sürümde destek; çeviriler; **her tweak `docs/TWEAKS.md`'de belgelenmiş mi** (belgelenmeyen tweak testten geçmez).

### VM test listesi
1. Performans → Yüksek performans aç → `powercfg /getactivescheme` Yüksek performans göstermeli. Kapat → önceki plan (genelde Dengeli) geri gelmeli.
2. Nihai Performans aç → onay penceresi çıkmalı; onaylayınca `powercfg /list`'te yeni "Nihai Performans" planı görünüp etkin olmalı. Kapat → plan **silinmeli**, önceki plan etkin olmalı. Win10 1709 VM varsa kart gri ve "daha yeni sürüm gerektirir" olmalı.
3. Nihai açıkken Yüksek performansı açın → Nihai kopyası silinmeli, Yüksek etkin olmalı; Yüksek'i kapatınca **Dengeli**'ye dönmeli.
4. Oyun Modu: Ayarlar → Oyun → Oyun Modu'nu kapatın, uygulamada "Kapalı" görünmeli; açın → Ayarlar'da açık görünmeli ve `AutoGameModeEnabled=1` olmalı. (Değer hiç yoksa "Durum bilinmiyor" görünür — bu durumda Ayarlar'da ne gösterdiğini not edin.)
5. Animasyonları kapat → menüler/pencereler animasyonsuz açılmalı, **hemen**, oturum kapatmadan. Sistem Özellikleri → Gelişmiş → Performans → Görsel Efektler'de ilgili kutular boş olmalı. Kapat → hepsi önceki haline dönmeli.
6. En iyi performans → pencere gölgeleri kaybolmalı, sürüklerken çerçeve görünmeli; yazılar yine yumuşak (ClearType) olmalı. Geri al → gölgeler geri gelmeli.
7. Dizüstünde (veya pil simülasyonunda) güç planı kartlarında pil uyarısı görünmeli.
8. Oturumu kapatıp açın: görsel efekt ayarları kalıcı olmalı.

### Bilinen sorunlar
- "Görev çubuğu animasyonları", "Aero Peek", "simge yerine küçük resim" gibi yalnızca registry ile değişen ve oturum kapatma gerektiren efektler bilinçli olarak dahil edilmedi.
- Oyun Modu değeri yokken varsayılanın "açık" olduğu belgelenmediği için durum "bilinmiyor" gösteriliyor; bu durumda anahtar açılıp değer 1 olarak yazılabilir.
- Nihai Performans planının durum tespiti, etkin planın adının şablonun adıyla aynı olmasına dayanıyor (VM'de doğrulanmalı).

---

## Aşama 5 — Gizlilik menüsü

### Yapılanlar
Yedi tweak; registry yolları Microsoft'un iki gizlilik makalesi ve Policy CSP sayfasından doğrulandı (bağlantılar `docs/TWEAKS.md`'de):

| Tweak | Risk | Ne değişir |
|---|---|---|
| Reklam kimliğini kapat | Düşük | `HKLM\...\Policies\Microsoft\Windows\AdvertisingInfo\DisabledByGroupPolicy=1` (belgeli) |
| Uyarlanmış deneyimleri kapat | Düşük | `HKCU\...\Policies\Microsoft\Windows\CloudContent\DisableTailoredExperiencesWithDiagnosticData=1` (belgeli) |
| Etkinlik geçmişini kapat | Düşük | `HKLM\...\Policies\Microsoft\Windows\System`: `EnableActivityFeed`, `PublishUserActivities`, `UploadUserActivities` = 0 (belgeli) |
| Tanılama verisi: yalnızca Gerekli | Düşük | `AllowTelemetry=1` — **Home/Pro'da sunulan seçenek** |
| Tanılama verisi: kapalı (Güvenlik) | Orta | `AllowTelemetry=0` — **yalnızca Enterprise/Education/Server**; diğerlerinde gri ve gerekçeli |
| Telemetri servisini durdur (DiagTrack) | **Orta** | Servis devre dışı + durdur; geri almada yeniden başlatılır |
| Telemetri görevlerini kapat | **Orta** | 4 görev (Compatibility Appraiser, ProgramDataUpdater, Consolidator, UsbCeip); olmayanlar atlanır |

- **Dürüstlük (PROJE.md §5):** Home/Pro'da "kapalı" seçeneği hiç sunulmuyor; "Gerekli" kartı Windows'un 0'ı 1 olarak uyguladığını açıkça söylüyor (Microsoft'un Policy CSP sayfasındaki ifadeye dayanarak).
- Politika ile yapılan değişikliklerde Ayarlar'ın "kuruluşunuz tarafından yönetiliyor" diyebileceği kartta yazıyor.
- ⚠ DiagTrack'i ve görevleri kapatmak **Microsoft tarafından belgelenmemiş**; bu yüzden Orta risk ve onay penceresiyle sunuluyor, açıklamada neyi etkileyebileceği yazıyor. Windows Update / Defender'a dokunulmuyor (§4.7).
- Tümü varsayılan kapalı; hiçbiri kendiliğinden uygulanmıyor. Gizlilik profili bunları yalnızca **önerir** (Aşama 6).
- Testler: her tweak için uygula/geri al; her sürümde tam olarak bir telemetri seçeneği; DiagTrack geri alınınca servisin yeniden başlaması; eksik görevlerin atlanması.

### VM test listesi
1. Win10/11 **Home veya Pro**: "Tanılama verisi: yalnızca Gerekli" açık, "kapalı (Güvenlik)" gri olmalı. **Enterprise/Education**: tersi.
2. Her gizlilik anahtarını açın; `regedit`'te yukarıdaki değerler oluşmalı. Ayarlar → Gizlilik → Genel / Tanılama ve geri bildirim / Etkinlik geçmişi'nde ilgili seçeneklerin kapalı ve "yönetiliyor" göründüğünü kontrol edin. Kapatın → değerler silinmeli (önceden yoksa).
3. DiagTrack: aç → onay penceresi; sonra `sc qc DiagTrack` → `DISABLED`, `sc query DiagTrack` → `STOPPED`. Kapat → başlangıç tipi eski haline (genelde AUTO_START) dönmeli ve servis **çalışıyor** olmalı.
4. Telemetri görevleri: aç → Görev Zamanlayıcı'da ilgili görevler "Devre dışı". Hangi görevlerin bu Windows sürümünde **bulunmadığını** not edin. Erişim engellendi hatası olursa (korumalı görev) uygulama hatayı göstermeli ve hiçbir şeyi değiştirmemiş olmalı (geri sarma).
5. Geri Al sayfasında tüm gizlilik değişiklikleri görünmeli; "Tümünü geri al" sonrası registry, servis ve görevler ilk haline dönmeli.

### Bilinen sorunlar
- `AdvertisingInfo` için ilke (HKLM) kullanıldı; kullanıcının Ayarlar'daki anahtarı kilitlenir. Daha hafif alternatif (yalnızca Ayarlar değeri) belgelenmiş olmadığı için tercih edilmedi.
- Uyarlanmış deneyimler kullanıcı başına (HKCU); farklı yönetici durumunda yanlış hesaba yazılır (üstteki uyarı gösterilir).
- Görev Zamanlayıcı'daki bazı Microsoft görevleri yeni sürümlerde korumalı olabilir (VM'de doğrulanmalı).

---

## Aşama 6 — Profiller, önce/sonra raporu, cilalama

### Yapılanlar
**Profiller** (Genel Bakış → "Profili incele…"):
- Önerilen profille açılır; dört profil arasında seçim yapılabilir. Her profil yalnızca **önerir**: tweak'ler işaretli liste olarak gelir, kullanıcı istemediklerinin işaretini kaldırır.
- Dengeli profil **yalnızca düşük riskli** tweak'leri önerir (testli). Zaten uygulanmış ya da bu sistemde desteklenmeyen öğeler gri ve nedeniyle gösterilir.
- "Seçilenleri uygula…" → onay penceresi (liste + risk) → toplu uygulama:
  1. Önce/sonra raporu için **başlangıç ölçümü** kaydedilir.
  2. İsteğe bağlı (varsayılan açık) **sistem geri yükleme noktası**.
  3. Her tweak kendi işleminde; ilerleme "Uygulanıyor 2/5: …" olarak gösterilir.
  4. Sonuç: kaç değişiklik uygulandı, hangileri geri sarıldı, geri yükleme noktasının durumu (oluşturuldu / büyük olasılıkla 24 saat sınırına takıldı / Sistem Koruması kapalı / hata) ve "karşılaştırma için yeniden başlatın" ipucu.

| Profil | Önerdikleri |
|---|---|
| Dengeli | Oyun Modu, reklam kimliği, uyarlanmış deneyimler (hepsi düşük risk) |
| Oyun / Performans | Yüksek performans planı, Oyun Modu |
| Düşük donanım | Animasyonları kapat (+ açıklamada Başlangıç sayfasına yönlendirme) |
| Gizlilik | Tüm gizlilik tweak'leri (sürüme uygun telemetri seçeneği dahil) |

**Önce/sonra raporu** (Genel Bakış'ta "Önce / sonra" kartı):
- Başlangıç noktası profil uygulanırken otomatik, ya da elle ("Şu anki durumu başlangıç noktası olarak kaydet") kaydedilir (`%ProgramData%\PwR-OptiCore\baseline.json`).
- Windows yeniden başlatılmadıysa: "Karşılaştırmak için yeniden başlatın".
- Yeniden başlatıldı ama olay 100 henüz yazılmadıysa: "birkaç dakika sonra Yeniden ölç'e basın".
- Hazırsa: açılış süresi, kullanılan bellek, başlangıç öğesi ve çalışan servis için önce → sonra ve yüzde değişim (yeşil = iyileşme, kırmızı = kötüleşme, ±%2 içi "yaklaşık aynı").
- Yeniden başlatma tespiti: şimdiki zaman − çalışma süresi > başlangıç noktasının zamanı.

**Cilalama**: Kullanılmayan "hazırlanıyor" sayfaları kaldırıldı; tüm gezinme sayfaları dolu.

### VM test listesi
1. Genel Bakış → Profili incele: önerilen profil seçili gelmeli. Profilleri değiştirince liste ve açıklama değişmeli; işaretler korunmalı.
2. Oyun profilini uygula (geri yükleme noktası işaretli) → onay → ilerleme → sonuç mesajı. Sistem Koruması açıksa `rstrui.exe` listesinde "PwR OptiCore – 0.1.0" noktası görünmeli.
3. Aynı gün ikinci kez başka bir profil uygula → mesaj "büyük olasılıkla yeni nokta oluşturulmadı (24 saat)" demeli. `rstrui.exe`'de gerçekten yeni nokta olmadığını doğrulayın — **bu sezgisel tespitin doğrulanması önemli.**
4. Sistem Korumasını kapatıp (Sistem Özellikleri → Sistem Koruması → Yapılandır → Kapat) uygula → "Sistem Koruması kapalı" mesajı; tweak'ler yine uygulanmış olmalı.
5. Profil uyguladıktan sonra Genel Bakış: "yeniden başlatın" durumu. VM'yi yeniden başlatıp uygulamayı açın: önce "açılış süresi henüz kaydedilmedi", birkaç dakika sonra "Yeniden ölç" ile tam karşılaştırma görünmeli.
6. "Karşılaştırmayı temizle" → kart başlangıç durumuna dönmeli; `baseline.json` silinmeli.
7. Geri Al → "Tüm değişiklikleri geri al" ile profil değişikliklerinin tamamı geri alınmalı.

---

## Genel durum (sabah özeti)

Tüm aşamalar (0–6) commit edildi; her aşama ayrı commit, ayrı inceleme yapılabilir:

```
Stage 0  iskelet, arayüz kabuğu, manifest, loglama, çeviri
Stage 1  sys katmanı, Tweak trait'i, journal, geri yükleme noktası
Stage 2  sistem analizi ve metrikler
Stage 3  başlangıç yöneticisi, temizlik, Geri Al sayfası
Stage 4  güç planları, Oyun Modu, görsel efektler
Stage 5  gizlilik menüsü
Stage 6  profiller, önce/sonra raporu
```

**Testler:** 75 otomatik test (mock backend + geçici klasörler), `fmt` ve `clippy -D warnings` hem Linux hem `x86_64-pc-windows-msvc` için temiz.

**Gerçek Windows'ta hiç çalıştırılmadı.** En kritik doğrulanacaklar (öncelik sırasıyla):
1. Uygulama açılıyor mu (manifest, UAC, ACL, COM güvenliği) — Aşama 1 madde 1–6.
2. `StartupApproved` biçimi Görev Yöneticisi ile uyumlu mu — Aşama 3 madde 2–5.
3. Geri yükleme noktası ve 24 saat tespiti — Aşama 6 madde 2–4.
4. Olay 100/101 alan adları — Aşama 2 madde 6, Aşama 3 madde 7.
5. Görsel efektlerin anında uygulanması — Aşama 4 madde 5–6.
6. Telemetri görevlerinin yönetici tarafından değiştirilebilmesi — Aşama 5 madde 4.

**Karar bekleyenler:**
- Varsayılan renderer: yazılım renderer'ı Linux'ta ~23 MB, OpenGL (Mesa yazılım GL) ~138 MB bellek kullandı. Windows'ta gerçek GPU ile ölçüp karar verelim.
- Uygulama ikonu yok.
- Farklı yönetici hesabıyla çalışmada HKCU yerine oturumdaki kullanıcının hive'ına (`HKEY_USERS\<SID>`) yazmak.

---

## Aşama 7 — Ek geliştirmeler (2. gün)

### Yapılanlar
- **Doğru kullanıcıya yazma:** UAC'yi başka bir yönetici onayladığında, oturumdaki `explorer.exe`'nin belirtecinden oturum açmış kullanıcının SID'i bulunuyor:
  - HKCU değişiklikleri (başlangıç, gizlilik, Oyun Modu) o kişinin hive'ına (`HKEY_USERS\<SID>`) yazılıyor.
  - Kullanıcı klasörleri (Temp, küçük resim önbelleği, Başlangıç klasörü) o kişinin belirteciyle çözülüyor.
  - Görsel efektler (yalnızca süreç kullanıcısına uygulanabiliyor) ve Geri Dönüşüm Kutusu bu durumda gerekçesiyle gri.
- **Yeni tweak'ler** (Microsoft Policy CSP ile doğrulandı):
  - *Oyun kaydını kapat (Game DVR)* — `AllowGameDVR=0`, Düşük risk, Oyun ve Düşük donanım profilleri.
  - *Store uygulamalarının arka planda çalışmasını durdur* — `LetAppsRunInBackground=2`, Orta risk, Düşük donanım profili.
  - İkisi de Pro ve üstü; Home'da gri. Saydamlık efekti belgelenmediği için **eklenmedi**.
- **Geri Dönüşüm Kutusu** temizlik hedefi (`SHQueryRecycleBinW` / `SHEmptyRecycleBinW`, belgeli API).
- **Açılış süresi geçmişi:** Genel Bakış'ta son 10 açılışın çubuk grafiği; ortalama, en hızlı ve en yavaş.
- **Ölçüm doğruluğu:** "Kullanılan bellek" artık uygulamanın kendi belleğini **içermiyor** (önce/sonra karşılaştırması ölçüm aracından etkilenmesin diye); düşülen miktar ipucunda yazıyor.
- **Tek örnek:** ikinci kopya "zaten çalışıyor" deyip çıkıyor (aynı journal'a iki süreç yazmasın).
- **Uygulama ikonu** (exe kaynağı + pencere + gezinme başlığı).
- **Onay penceresi klavye ile:** açılınca odak alır; Esc iptal, Enter onay.
- **Geri Al geçmişi:** geri alınmış ve otomatik geri sarılmış kayıtlar (hata nedeniyle birlikte) salt okunur.
- **Başlangıç sıralaması:** Windows'un açılışı en çok yavaşlattığını kaydettiği öğe en üstte.
- **CI:** `.github/workflows/ci.yml` — Windows MSVC'de fmt, clippy, test, release derlemesi ve `pwr-opticore.exe` artefaktı; Linux'ta clippy ve testler. Depo GitHub'a push edildiğinde çalışır.

### VM test listesi
1. Standart kullanıcıyla oturum açın, uygulamayı yönetici şifresiyle çalıştırın. Üstte "farklı hesap" uyarısı çıkmalı. Bir başlangıç öğesini kapatın → **standart kullanıcının** Görev Yöneticisi'nde devre dışı görünmeli (yöneticinin değil). Görsel efekt kartları ve Geri Dönüşüm Kutusu gri olmalı.
2. Aynı senaryoda kullanıcı Temp taraması, standart kullanıcının `%LOCALAPPDATA%\Temp` klasörünü göstermeli.
3. Pro'da Game DVR → `HKLM\SOFTWARE\Policies\Microsoft\Windows\GameDVR\AllowGameDVR=0`; Win+G'de kayıt kullanılamıyor olmalı. Home'da kart gri olmalı.
4. Arka plan uygulamaları → Ayarlar'da arka plan izinleri "kuruluşunuz tarafından yönetiliyor" olmalı.
5. Geri Dönüşüm Kutusu'na birkaç dosya atın → Temizlik'te boyut doğru görünmeli; temizlikten sonra kutu boş olmalı (onay penceresi bizden, Windows'tan değil).
6. Genel Bakış'ta "Son açılış süreleri" grafiği, Olay Görüntüleyicisi'ndeki olay 100 kayıtlarıyla uyuşmalı.
7. Uygulama açıkken ikinci kez çalıştırın → "zaten çalışıyor" mesajı; ilk pencere etkilenmemeli.
8. Exe'nin Explorer'da ve görev çubuğunda ikonu görünmeli.

---

## Aşama 8 — "Sonraki sürümler" listesi

### Yapılanlar
1. **Profil dışa/içe aktarma** — Profiller sayfasında "Seçimi dışa aktar…" (`<ad>.opticore.json`) ve "İçe aktar…". İçe aktarılan profil yalnızca listeye eklenir; **hiçbir şey kendiliğinden uygulanmaz**. Yalnızca kataloğdaki tweak kimlikleri kabul edilir, bilinmeyenler bildirilir, 256 KB'tan büyük ve daha yeni biçimli dosyalar reddedilir.
2. **Komut satırı arayüzü** — `pwr-opticore-cli.exe` (ayrı konsol programı, `asInvoker`): `analyze`, `list`, `apply`, `revert [--all]`, `profile <ad|dosya>`, `startup list/enable/disable`, `cleanup scan/run [--target=…]`, `journal`, `maintenance`; `--yes`, `--json`, `--restore-point`.
   - Arayüzle aynı journal ve kurallar: önce kayıt, orta/yüksek risk için onay, ortak tek örnek kilidi.
   - Okuma komutları normal terminalde çalışır; değişiklik yapanlar yönetici değilse çıkış kodu 3 ile durur.
   - Tüm metinler çevrili; çıkış kodları `help`'te.
3. **Zamanlanmış otomatik bakım** (Temizlik → Otomatik) — haftalık Görev Zamanlayıcı görevi `pwr-opticore-cli maintenance` çalıştırır (yalnızca geçici dosyalar ve hata raporları, Temizlik kurallarıyla; Geri Dönüşüm Kutusu ve tweak'ler asla). Pilde çalışmaz.
   - Journal'a yazılır; kapatınca görev silinir. Aynı adlı, uygulamanın oluşturmadığı bir görevin üzerine asla yazılmaz.
   - **Güvenlik:** görev yönetici yetkisiyle sorgusuz çalıştığı için yalnızca CLI **Program Files** altındaysa sunulur (aksi halde kullanıcı yetkisindeki bir zararlı exe'yi değiştirip UAC'yi atlayabilirdi).
4. **Önceden yüklü uygulamaları kaldırma** (Temizlik → Önceden yüklü uygulamalar) — `PackageManager` ile yalnızca bu kullanıcı için kaldırır.
   - İncelenmiş **izin listesi**: Haberler, Hava Durumu, Solitaire, İpuçları, Clipchamp, Cortana, tanıtım uygulamaları (Candy Crush, Spotify, Disney+…). Store, güvenlik, Edge, Fotoğraflar, Hesap Makinesi, Not Defteri, Paint vb. asla gösterilmez.
   - Journal ile geri alınamaz (açıkça yazıyor). Her kaldırılan uygulama **önceden** kaydedilir ve "Store'dan yeniden yükle" bağlantısı verilir.
5. **Servis optimizasyonu** — bilinçli olarak çok dar:
   - İndirilen Haritalar Yöneticisi (Düşük risk) ve Program Uyumluluk Yardımcısı (Orta risk).
   - Yalnızca Otomatik → **Elle**; devre dışı bırakma veya durdurma yok.
   - Microsoft'un servis kılavuzunda "devre dışı bırakılabilir" denenler seçildi. Kılavuz Windows Server 2016 için yazılmış; bu dokümanda belirtiliyor.
   - TrkWks (kılavuzda "öneri yok"), SysMain ve Windows Search dahil edilmedi. Kazancın küçük olduğu kartlarda yazıyor.

### VM test listesi
1. Profiller → bir profil seçip "Seçimi dışa aktar…" → dosya kaydedilmeli. Başka bir VM'de "İçe aktar…" → liste görünmeli, hiçbir şey uygulanmamış olmalı. Dosyaya elle bilinmeyen bir kimlik ekleyin → "1 öğe atlandı" mesajı.
2. **Normal** (yönetici olmayan) terminalde `pwr-opticore-cli analyze` ve `list` çalışmalı; `apply performance.game_mode` → "yönetici olarak çalıştırın" ve çıkış kodu 3 (`echo %errorlevel%`).
3. **Yönetici** terminalinde `pwr-opticore-cli apply power.ultimate_performance` → onay sorusu; `n` → hiçbir şey değişmemeli; `--yes` ile uygulanmalı. Uygulama açıkken aynı komut → "zaten değişiklik yapıyor" (çıkış kodu 4). `revert --all` → hepsi geri gelmeli; uygulamanın Geri Al sayfası da aynı listeyi göstermeli.
4. Uygulamayı `C:\Program Files\PwR OptiCore\` altına kopyalayın (iki exe birlikte). Temizlik → Haftalık otomatik temizlik → onay → Görev Zamanlayıcı'da `PwR-OptiCore weekly maintenance` görevi: "En yüksek ayrıcalıklarla çalıştır", tetikleyici pazar 12:00, "Pilde başlatma" işaretli. Görevi elle "Çalıştır" → `logs\opticore-cli.log`'da `maintenance done`. Kapatınca görev silinmeli. Masaüstünden çalıştırılan kopyada kart "Program Files" gerekçesiyle gri olmalı.
5. Temizlik → "Kaldırılabilecek uygulamaları göster" → listede yalnızca izin listesindekiler; Hesap Makinesi, Fotoğraflar, Store vb. **olmamalı**. Birini kaldırın → Başlat menüsünden kaybolmalı; "Store'dan yeniden yükle" Store sayfasını açmalı ve yeniden yükleme çalışmalı. Diğer kullanıcı hesaplarında uygulama hâlâ durmalı.
6. Servisler: `sc qc MapsBroker` → uygulamadan sonra `DEMAND_START`, geri almadan sonra `AUTO_START` (gecikmeli). PcaSvc için onay penceresi çıkmalı. Önce/sonra raporunda "Çalışan servis" farkı görülebilir.

### Bilinen sorunlar
- Zamanlanmış görev çalışırken bir konsol penceresi kısa süre görünebilir.
- Uygulama ya da CLI açıkken bakım görevi kilit nedeniyle o hafta atlanır (log'a yazılır).
- Uygulama kaldırma yalnızca geçerli kullanıcı içindir; yeni oluşturulan hesaplarda uygulamalar yine gelir (bilinçli: sağlanmış paketlere dokunulmaz).

---

## Aşama 9 — Hata ayıklama turu ve ek özellikler

### Bulunan ve düzeltilen hatalar
- **Güvenlik (önemli):** Standart kullanıcı uygulama hiç çalışmadan önce `C:\ProgramData\PwR-OptiCore\journal\` klasörünü oluşturup içine sahte "yarıda kalmış" bir kayıt koyabiliyordu. Açılıştaki otomatik kurtarma bu kayıttaki değeri **yönetici olarak** registry'ye yazardı (yetki yükseltme). Klasör izinlerini düzeltmek içerideki dosyaları temizlemiyordu. Artık:
  - sahibi Administrators/SYSTEM olmayan veri klasörü kenara taşınıyor (`PwR-OptiCore.untrusted-<zaman>`) ve yerine temiz, korumalı bir klasör oluşturuluyor;
  - sahibi Administrators/SYSTEM olmayan journal dosyaları hiç okunmuyor.
- Bilinmeyen bir tweak kimliği gelirse sayfa "meşgul" durumunda takılı kalıyordu.
- CLI, yönetici olmadan çalışan okuma komutlarında veri klasörünü normal kullanıcı adına oluşturabiliyordu.
- Önceden yüklü uygulamalar bölümü dil değişince yeniden çizilmiyordu.
- Dosya aç/kaydet pencereleri, COM tek iş parçacıklı modda başlatılmamış bir iş parçacığında sessizce açılmayabilirdi.
- Linux geliştirme ortamında işlem listesi iş parçacıklarını da sayıyordu (Windows'u etkilemiyordu, yine de düzeltildi).

### Otomatik duman testi
Uygulama sanal ekranda iki tur boyunca tüm sayfalar gezilerek, anahtarlar açılıp kapatılarak, temizlik taranarak ve "Tümünü geri al" çalıştırılarak denendi: log'da panik veya hata yok.

### Wine denemesi
Gerçek `.exe`'yi Linux'ta Wine ile çalıştırmayı denedim; Wine bu ortamda kendi açılışında çöktüğü için (`free(): invalid pointer`, programdan bağımsız) olmadı. Gerçek Windows testi VM'de yapılmalı.

### Yeni özellikler
- **En çok bellek kullanan programlar** (Genel Bakış): aynı programın işlemleri toplanır (ör. "chrome.exe · 23 işlem"), Windows ile başlayanlar işaretlenir.
- **Tanılama raporu** (Ayarlar → Hakkında): sürüm, çizim modu, sistem bilgisi, tüm journal ve günlüğün son 300 satırı tek bir metin dosyasında. Yalnızca seçtiğiniz yere kaydedilir, hiçbir yere gönderilmez.

### VM test listesi
1. Uygulamayı ilk kez açmadan önce **standart kullanıcıyla** `C:\ProgramData\PwR-OptiCore\journal` klasörünü oluşturup içine bir `x.json` koyun, sonra uygulamayı açın: klasör `PwR-OptiCore.untrusted-…` adıyla kenara alınmalı, yeni klasörün sahibi Administrators olmalı, log'da `quarantined` satırı olmalı.
2. Genel Bakış → "En çok bellek kullanan programlar" Görev Yöneticisi → Ayrıntılar'daki bellek değerleriyle kabaca uyuşmalı (Görev Yöneticisi "özel çalışma kümesi" gösterir; burada çalışma kümesi gösterildiği için biraz daha yüksek olabilir).
3. Ayarlar → "Tanılama raporunu kaydet…" → Windows'un kaydetme penceresi açılmalı; kaydedilen dosya okunabilir olmalı.
4. Profiller → Dışa/İçe aktar pencereleri açılmalı (bu turdaki STA düzeltmesinin testi).
