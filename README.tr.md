# Perch

Perch, SartWC için klavyeyle yönetilen bir Wayland çubuğudur. Ortada etkin uygulamanın simgesi, pil ve saat bulunur. RAM veya takas alanı kullanımı %50’yi geçtiğinde uyarı görünür. Sistem tepsisi yalnızca içinde uygulama varken yer kaplar.

![Bildirimler](docs/screenshots/notifications.png)

## Kullanım

Nix paketi kuruluysa `perch` komutuyla başlatın. Alt+F pencere seçiciyi, Super+Space panel listesini açar. Alt+N bildirimleri duraklatır veya sürdürür. Sağ Alt bildirimleri kapatır. Super+I geçmişi açar.

```sh
perch msg status --json
perch config path
perch config validate
perch config effective
```

`perch config effective --offline` dosyadaki değerleri varsayılanlarla birleştirir. Yapılandırma dosyası varsayılan olarak `~/.config/linux-perch/config.toml` konumundadır.

## Geliştirme

NixOS üzerinde `./dev.sh --build-only` derleme yapar. `./dev.sh` çalışan çubuğu da değiştirir. `./check.sh --rust` Rust ve komut satırı testlerini çalıştırır. Tam masaüstü testleri için `./check.sh` ve Transcrust kaynakları gerekir.

[İngilizce kılavuz](README.md) · [Kısayollar](JOHN-README.md) · [Kaynak proje](https://github.com/umutderler66/linux-perch) · [MIT lisansı](LICENSE)
