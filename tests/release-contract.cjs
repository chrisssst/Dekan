const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');
const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root,file),'utf8');
const manifest = JSON.parse(read('docs/releases/2.5-preservation.json'));
const hash = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const updateKey = read('crates/dekan-app/src/updates/self_update/mod.rs').match(/const RELEASE_PUBLIC_KEY: \[u8; 32\] = \[[^]*?\n\];/)[0];
assert.equal(hash(updateKey.replace(/\s/g,'')),manifest.update_public_key_sha256);
for (const [file, expected] of Object.entries(manifest.binary_assets)) {
  assert.equal(hash(fs.readFileSync(path.join(root,file))), expected, file);
}
const native = JSON.parse(read('vendor/native/manifest.json'));
for (const [file, expected] of Object.entries(manifest.imported_source)) {
  assert.equal(hash(read(file).replaceAll('\r\n','\n')), expected, file);
}
assert.deepEqual(manifest.launcher_icon, native.launcher_icon);
assert.equal(manifest.upstream_inputs[native.source_installer.file], native.source_installer.sha256);
for (const entry of native.files) {
  const bytes = fs.readFileSync(path.join(root, 'vendor/native', entry.file));
  assert.equal(bytes.length, entry.size);
  assert.equal(hash(bytes), entry.sha256);
  assert.ok(read('crates/dekan-inject/src/ltf/native_bundle/mod.rs').includes(entry.sha256));
}
for (const [file, expected] of Object.entries(manifest.source_identity)) {
  assert.equal(hash(read(file).replaceAll('\r\n','\n')), expected, file);
}
assert.match(read('Cargo.toml'), /version = "2\.5\.0"/);
assert.match(read('Cargo.toml'), /repository = "https:\/\/github.com\/chrisssst\/Dekan"/);
const language = read('crates/dekan-platform/src/ui/locale/lang.rs');
assert.match(language,/pub enum Language \{\s*Turkish,\s*English,?\s*\}/);
assert.match(language,/ALL: \[Self; 2\]/);
const keys = source => [...source.matchAll(/^    (\w+):/gm)].map(m=>m[1]).sort();
const en = read('crates/dekan-platform/src/ui/locale/i18n/en.rs');
const tr = read('crates/dekan-platform/src/ui/locale/i18n/tr.rs');
assert.deepEqual(keys(en), keys(tr));
for(const source of [en,tr]) {
  for(const key of ['panel_theme','panel_theme_classic','panel_theme_crimson','panel_theme_obsidian']) {
    assert.match(source,new RegExp('    '+key+': "[^"\\n]+"'));
  }
}
const installer = read('installer/dekan.iss');
assert.match(installer,/#define MyAppName "Dekan"/);
assert.ok(installer.includes(native.files.find(entry => entry.file === 'dekan_launcher.exe').sha256));
assert.equal(installer.match(/^AppId=(.+)$/m)[1],manifest.installer_app_id);
for (const [file, declarations] of Object.entries(manifest.preserved_constants)) {
  for(const declaration of declarations) assert.ok(read(file).includes(declaration), file);
}
const languages = [...installer.matchAll(/^Name: "([^"]+)"; MessagesFile:/gm)].map(m=>m[1]);
assert.deepEqual(languages,['turkish','english']);
assert.match(installer,/THIRD-PARTY-NOTICES.md/);
assert.ok(!fs.existsSync(path.join(root, "licenses")));
assert.ok(!installer.includes('DestName: "LICENSE.txt"'));
assert.ok(!/^Source: "\.\.\\LICENSE"/m.test(installer));
assert.ok(installer.includes('Name: "{app}\\LICENSE.txt"'));
assert.ok(installer.includes('Name: "{app}\\licenses"'));
assert.match(read('LICENSE'),/Copyright \(c\) 2026 Dekan/);
assert.match(read('THIRD-PARTY-NOTICES.md'),/Copyright \(c\) 2026 Isllan Toso/);
assert.ok(read('THIRD-PARTY-NOTICES.md').includes(read('LICENSE').trim()));
for(const file of ['vendor/native/dekan_launcher.exe','vendor/native/dekan_bridge.dll','crates/dekan-inject/src/ltf/native_bundle/mod.rs']) {
  let ignored=false;
  try { execFileSync('git',['check-ignore','--quiet',file],{cwd:root,stdio:'ignore'}); ignored=true; }
  catch(error) { if(error.status!==1) throw error; }
  assert.equal(ignored,false,`${file} must survive a GitHub upload`);
}
console.log('Release contract passed: Dekan identity, original artwork and integrations, TR/EN dictionaries, installer identity, MIT notices and GitHub inclusion.');
