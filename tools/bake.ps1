# Run from the Tycho root, under build-lock.ps1. Only needed to refresh the embedded surface.
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force target,assets|Out-Null
foreach ($name in 'lroc_color_2k.jpg','ldem_16_uint.tif') {
    if (!(Test-Path "target/$name")) {
        Invoke-WebRequest "https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004700/a004720/$name" -OutFile "target/$name"
    }
}
ffmpeg -v error -y -i target/lroc_color_2k.jpg -pix_fmt gray -f rawvideo target/color.raw
if ($LASTEXITCODE) {exit $LASTEXITCODE}
ffmpeg -v error -y -i target/ldem_16_uint.tif -pix_fmt gray16le -f rawvideo target/dem.raw
if ($LASTEXITCODE) {exit $LASTEXITCODE}
rustc -O tools/bake.rs -o target/bake.exe
if ($LASTEXITCODE) {exit $LASTEXITCODE}
./target/bake.exe
exit $LASTEXITCODE
