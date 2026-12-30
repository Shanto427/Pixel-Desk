// Pixel Desk: Sessions (session log + PDF report) and Clients (address book).
//
// Data is written by the Rust side into local options as JSON:
//   'pixel-session-log':  [{"ts":..,"peer":"..","name":"..","dur":..,"blur":..}]
//   'pixel-address-book': {"<peer id>": {"name":"..","note":"..","last":..}}
//     (object keyed by peer id — the shape the Rust side writes; the older
//     list shape [{"id":..}] is still read for compatibility, and saving
//     always writes the object shape so Rust and Dart cannot wipe each
//     other's entries)
// ts/last may be epoch seconds, epoch milliseconds or an ISO date string;
// dur is seconds. Parsing here is deliberately tolerant of those shapes.

import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:image/image.dart' as img;
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';

const _pixelIndigo = Color(0xFF4F46E5);
const _pixelViolet = Color(0xFF7C3AED);

String _s(dynamic v) => v == null ? '' : v.toString();

int _tsMillis(dynamic v) {
  if (v is num) {
    final n = v.toInt();
    if (n > 100000000000) return n; // already milliseconds
    if (n > 100000000) return n * 1000; // seconds
    return 0;
  }
  final parsed = DateTime.tryParse(_s(v));
  return parsed?.millisecondsSinceEpoch ?? 0;
}

String _fmtDate(dynamic v) {
  final ms = _tsMillis(v);
  if (ms == 0) return _s(v);
  final d = DateTime.fromMillisecondsSinceEpoch(ms).toLocal();
  String two(int n) => n.toString().padLeft(2, '0');
  return '${d.year}-${two(d.month)}-${two(d.day)} ${two(d.hour)}:${two(d.minute)}';
}

String _fmtDuration(dynamic v) {
  final secs = v is num ? v.toInt() : int.tryParse(_s(v));
  if (secs == null) return _s(v);
  if (secs < 60) return '${secs}s';
  final h = secs ~/ 3600;
  final m = (secs % 3600) ~/ 60;
  final s = secs % 60;
  if (h > 0) return '${h}h ${m}m';
  return s > 0 ? '${m}m ${s}s' : '${m}m';
}

bool _truthy(dynamic v) =>
    v == true || v == 1 || _s(v).toLowerCase() == 'true' || _s(v) == 'Y';

List<Map<String, dynamic>> _readOptionList(String key) {
  try {
    final raw = bind.mainGetLocalOption(key: key);
    if (raw.trim().isEmpty) return [];
    final decoded = jsonDecode(raw);
    if (decoded is List) {
      return decoded
          .whereType<Map>()
          .map((e) => e.map((k, v) => MapEntry(k.toString(), v)))
          .toList();
    }
  } catch (_) {
    // Malformed option: show an empty list instead of crashing the home page.
  }
  return [];
}

/// Address book entries as a list of {id, name, note, last}, read from
/// the Rust object shape {"<id>": {name, note, last}}; the legacy list
/// shape [{"id": ...}] is accepted so older data is not lost.
List<Map<String, dynamic>> _readAddressBook() {
  try {
    final raw = bind.mainGetLocalOption(key: 'pixel-address-book');
    if (raw.trim().isEmpty) return [];
    final decoded = jsonDecode(raw);
    if (decoded is Map) {
      return decoded.entries.map((e) {
        final v = e.value;
        final entry = v is Map
            ? v.map((k, val) => MapEntry(k.toString(), val))
            : <String, dynamic>{};
        entry['id'] = e.key.toString();
        return entry;
      }).toList();
    }
    if (decoded is List) {
      return decoded
          .whereType<Map>()
          .map((e) => e.map((k, v) => MapEntry(k.toString(), v)))
          .toList();
    }
  } catch (_) {
    // Malformed option: show an empty list instead of crashing.
  }
  return [];
}

Widget _header(BuildContext context, String title,
    {required VoidCallback onRefresh, Widget? action}) {
  return Padding(
    padding: const EdgeInsets.fromLTRB(16, 14, 8, 8),
    child: Row(
      children: [
        Expanded(
          child: Text(translate(title),
              style: Theme.of(context)
                  .textTheme
                  .titleMedium
                  ?.copyWith(fontWeight: FontWeight.w600)),
        ),
        if (action != null) action,
        IconButton(
          tooltip: translate('Refresh'),
          icon: const Icon(Icons.refresh, size: 20, color: _pixelIndigo),
          onPressed: onRefresh,
        ),
      ],
    ),
  );
}

Widget _emptyState(String text) {
  return Center(
    child: Padding(
      padding: const EdgeInsets.all(24),
      child: Text(translate(text),
          textAlign: TextAlign.center,
          style: const TextStyle(color: Colors.grey)),
    ),
  );
}

BoxDecoration _cardDecoration(BuildContext context) {
  return BoxDecoration(
    color: Theme.of(context).colorScheme.background,
    border: Border.all(color: _pixelIndigo.withOpacity(0.35)),
    borderRadius: BorderRadius.circular(10),
  );
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

class PixelSessionsView extends StatefulWidget {
  const PixelSessionsView({Key? key}) : super(key: key);

  @override
  State<PixelSessionsView> createState() => _PixelSessionsViewState();
}

class _PixelSessionsViewState extends State<PixelSessionsView> {
  List<Map<String, dynamic>> _sessions = [];

  @override
  void initState() {
    super.initState();
    _sessions = _load();
  }

  @override
  void didUpdateWidget(covariant PixelSessionsView oldWidget) {
    super.didUpdateWidget(oldWidget);
    // Home page rebuilds when the tab changes: pick up sessions logged
    // since this view was first built.
    _sessions = _load();
  }

  List<Map<String, dynamic>> _load() {
    final list = _readOptionList('pixel-session-log');
    list.sort((a, b) => _tsMillis(b['ts']).compareTo(_tsMillis(a['ts'])));
    return list;
  }

  void _refresh() => setState(() => _sessions = _load());

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _header(context, 'Sessions', onRefresh: _refresh),
        Expanded(
          child: _sessions.isEmpty
              ? _emptyState(
                  'No sessions yet. Finished sessions will appear here.')
              : ListView.separated(
                  padding: const EdgeInsets.fromLTRB(16, 4, 16, 16),
                  itemCount: _sessions.length,
                  separatorBuilder: (_, __) => const SizedBox(height: 8),
                  itemBuilder: (context, i) {
                    final s = _sessions[i];
                    final name = _s(s['name']);
                    final peer = _s(s['peer']);
                    final blur = _truthy(s['blur']);
                    return Container(
                      decoration: _cardDecoration(context),
                      child: ListTile(
                        leading: const CircleAvatar(
                          backgroundColor: _pixelIndigo,
                          child: Icon(Icons.history,
                              color: Colors.white, size: 20),
                        ),
                        title: Text(name.isNotEmpty ? name : peer,
                            maxLines: 1, overflow: TextOverflow.ellipsis),
                        subtitle: Text(
                          '${_fmtDate(s['ts'])}  •  '
                          '${translate('Duration')}: ${_fmtDuration(s['dur'])}'
                          '${peer.isNotEmpty && name.isNotEmpty ? '  •  ID: $peer' : ''}'
                          '${blur ? '  •  ${translate('Privacy blur used')}' : ''}',
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        trailing: OutlinedButton.icon(
                          style: OutlinedButton.styleFrom(
                            foregroundColor: _pixelViolet,
                            side: const BorderSide(color: _pixelViolet),
                            visualDensity: VisualDensity.compact,
                          ),
                          icon: const Icon(Icons.picture_as_pdf_outlined,
                              size: 16),
                          label: const Text('PDF'),
                          onPressed: () => _exportPdf(context, s),
                        ),
                      ),
                    );
                  },
                ),
        ),
      ],
    );
  }

  Future<void> _exportPdf(
      BuildContext context, Map<String, dynamic> session) async {
    try {
      final file = await _writeSessionPdf(session);
      if (!context.mounted) return;
      await showDialog<void>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: Text(translate('Session report saved')),
          content: SelectableText(file.path),
          actions: [
            TextButton(
              onPressed: () {
                Clipboard.setData(ClipboardData(text: file.path));
                showToast(translate('Copied'));
              },
              child: Text(translate('Copy path')),
            ),
            ElevatedButton(
              onPressed: () => Navigator.pop(ctx),
              child: Text(translate('OK')),
            ),
          ],
        ),
      );
    } catch (e) {
      if (!context.mounted) return;
      await showDialog<void>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: Text(translate('Failed')),
          content: Text('$e'),
          actions: [
            ElevatedButton(
              onPressed: () => Navigator.pop(ctx),
              child: Text(translate('OK')),
            ),
          ],
        ),
      );
    }
  }
}

Future<File> _writeSessionPdf(Map<String, dynamic> s) async {
  final name = _s(s['name']);
  final peer = _s(s['peer']);
  final lines = <String>[
    'Session Report',
    '',
    'Date: ${_fmtDate(s['ts'])}',
    'Client: ${name.isNotEmpty ? name : peer}',
    if (peer.isNotEmpty) 'Client ID: $peer',
    'Duration: ${_fmtDuration(s['dur'])}',
    'Privacy blur: ${_truthy(s['blur']) ? 'Yes' : 'No'}',
    '',
    'Generated by Pixel Desk',
  ];
  // Pixel Desk logo (assets/logo.png) for the PDF header; falls back to
  // the text header if the asset cannot be decoded.
  img.Image? logo;
  try {
    final data = await rootBundle.load('assets/logo.png');
    logo = img.decodePng(data.buffer.asUint8List());
    if (logo != null && logo.width > 720) {
      logo = img.copyResize(logo, width: 720);
    }
  } catch (_) {
    logo = null;
  }
  final bytes = _buildSimplePdf(lines, logo: logo);

  final home = Platform.environment['USERPROFILE'] ??
      Platform.environment['HOME'] ??
      '';
  Directory? dir;
  if (home.isNotEmpty) {
    for (final sub in ['Downloads', 'Documents']) {
      final candidate = Directory('$home${Platform.pathSeparator}$sub');
      if (await candidate.exists()) {
        dir = candidate;
        break;
      }
    }
    dir ??= Directory(home);
  }
  final saveDir = dir ?? Directory.systemTemp;

  final stamp = DateTime.now();
  String two(int n) => n.toString().padLeft(2, '0');
  // No peer/client ID in the filename: the report itself identifies the
  // client, and filenames leak through shares, screenshots and sync tools.
  final fileName = 'pixel-session-${stamp.year}${two(stamp.month)}'
      '${two(stamp.day)}-${two(stamp.hour)}${two(stamp.minute)}'
      '${two(stamp.second)}.pdf';
  final file = File('${saveDir.path}${Platform.pathSeparator}$fileName');
  await file.writeAsBytes(bytes, flush: true);
  return file;
}

/// Minimal one-page PDF written by hand (no extra pub dependency).
/// First line after the header is treated as the report title. When a
/// decoded [logo] is given it is embedded as an RGB image with an alpha
/// mask in a white header (the logo's dark text stays readable as-is);
/// otherwise a text header band is drawn.
List<int> _buildSimplePdf(List<String> lines, {img.Image? logo}) {
  String esc(String text) {
    final buf = StringBuffer();
    for (final rune in text.runes) {
      if (rune == 0x5C || rune == 0x28 || rune == 0x29) {
        buf.write('\\${String.fromCharCode(rune)}');
      } else if (rune >= 32 && rune < 127) {
        buf.writeCharCode(rune);
      } else if (rune == 0x2022) {
        buf.write('-');
      } else {
        buf.write('?');
      }
    }
    return buf.toString();
  }

  final content = StringBuffer();
  if (logo != null) {
    // White header, logo at its natural aspect (max 240pt wide, 80pt
    // tall), thin indigo rule underneath.
    var w = 240.0;
    var h = w * logo.height / logo.width;
    if (h > 80) {
      h = 80;
      w = h * logo.width / logo.height;
    }
    final x = 48.0;
    final y = 842 - 28 - h;
    content
      ..writeln('1 1 1 rg')
      ..writeln('0 ${842 - 28 - h - 14} 595 ${28 + h + 14} re f')
      ..writeln('q $w 0 0 $h $x $y cm /Im1 Do Q')
      ..writeln('0.31 0.27 0.90 rg')
      ..writeln('0 ${842 - 28 - h - 17} 595 3 re f');
  } else {
    // Indigo header band with the Pixel Web name.
    content
      ..writeln('0.31 0.27 0.90 rg')
      ..writeln('0 742 595 100 re f')
      ..writeln('BT /F2 26 Tf 1 1 1 rg 48 782 Td (Pixel Web) Tj ET')
      ..writeln('BT /F1 11 Tf 1 1 1 rg 48 762 Td (Pixel Desk) Tj ET');
  }
  var y = 700;
  for (var i = 0; i < lines.length; i++) {
    final line = lines[i];
    if (line.isNotEmpty) {
      if (i == 0) {
        content.writeln(
            'BT /F2 18 Tf 0.12 0.12 0.18 rg 48 $y Td (${esc(line)}) Tj ET');
      } else {
        content.writeln(
            'BT /F1 12 Tf 0.12 0.12 0.18 rg 48 $y Td (${esc(line)}) Tj ET');
      }
    }
    y -= i == 0 ? 34 : 24;
  }
  final contentBytes = latin1.encode(content.toString());

  // Objects are assembled as bytes so the (binary) image streams keep
  // correct xref offsets.
  final objects = <List<int>>[];
  List<int> ascii(String s) => latin1.encode(s);
  objects.add(ascii('<< /Type /Catalog /Pages 2 0 R >>'));
  objects.add(ascii('<< /Type /Pages /Kids [3 0 R] /Count 1 >>'));
  final resources = logo != null
      ? '<< /Font << /F1 4 0 R /F2 5 0 R >> /XObject << /Im1 7 0 R >> >>'
      : '<< /Font << /F1 4 0 R /F2 5 0 R >> >>';
  objects.add(ascii('<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] '
      '/Resources $resources /Contents 6 0 R >>'));
  objects.add(ascii('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'));
  objects.add(
      ascii('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>'));
  objects.add(<int>[
    ...ascii('<< /Length ${contentBytes.length} >>\nstream\n'),
    ...contentBytes,
    ...ascii('endstream'),
  ]);
  if (logo != null) {
    final rgb = <int>[];
    final alpha = <int>[];
    for (var yy = 0; yy < logo.height; yy++) {
      for (var xx = 0; xx < logo.width; xx++) {
        final px = logo.getPixel(xx, yy);
        rgb.addAll([px.r.toInt(), px.g.toInt(), px.b.toInt()]);
        alpha.add(px.a.toInt());
      }
    }
    final rgbZ = ZLibEncoder().convert(rgb);
    final alphaZ = ZLibEncoder().convert(alpha);
    objects.add(<int>[
      ...ascii('<< /Type /XObject /Subtype /Image /Width ${logo.width} '
          '/Height ${logo.height} /ColorSpace /DeviceRGB '
          '/BitsPerComponent 8 /Filter /FlateDecode /SMask 8 0 R '
          '/Length ${rgbZ.length} >>\nstream\n'),
      ...rgbZ,
      ...ascii('\nendstream'),
    ]);
    objects.add(<int>[
      ...ascii('<< /Type /XObject /Subtype /Image /Width ${logo.width} '
          '/Height ${logo.height} /ColorSpace /DeviceGray '
          '/BitsPerComponent 8 /Filter /FlateDecode '
          '/Length ${alphaZ.length} >>\nstream\n'),
      ...alphaZ,
      ...ascii('\nendstream'),
    ]);
  }

  final pdf = <int>[...ascii('%PDF-1.4\n')];
  final offsets = <int>[];
  for (var i = 0; i < objects.length; i++) {
    offsets.add(pdf.length);
    pdf.addAll(ascii('${i + 1} 0 obj\n'));
    pdf.addAll(objects[i]);
    pdf.addAll(ascii('\nendobj\n'));
  }
  final xrefPos = pdf.length;
  final tail = StringBuffer()
    ..writeln('xref')
    ..writeln('0 ${objects.length + 1}')
    ..writeln('0000000000 65535 f ');
  for (final offset in offsets) {
    tail.writeln('${offset.toString().padLeft(10, '0')} 00000 n ');
  }
  tail
    ..writeln('trailer')
    ..writeln('<< /Size ${objects.length + 1} /Root 1 0 R >>')
    ..writeln('startxref')
    ..writeln('$xrefPos')
    ..write('%%EOF\n');
  pdf.addAll(ascii(tail.toString()));
  return pdf;
}

// ---------------------------------------------------------------------------
// Clients
// ---------------------------------------------------------------------------

class PixelClientsView extends StatefulWidget {
  const PixelClientsView({Key? key}) : super(key: key);

  @override
  State<PixelClientsView> createState() => _PixelClientsViewState();
}

class _PixelClientsViewState extends State<PixelClientsView> {
  List<Map<String, dynamic>> _clients = [];

  @override
  void initState() {
    super.initState();
    _clients = _load();
  }

  @override
  void didUpdateWidget(covariant PixelClientsView oldWidget) {
    super.didUpdateWidget(oldWidget);
    _clients = _load();
  }

  List<Map<String, dynamic>> _load() {
    final list = _readAddressBook();
    list.sort((a, b) {
      final byLast = _tsMillis(b['last']).compareTo(_tsMillis(a['last']));
      if (byLast != 0) return byLast;
      return _s(a['name']).toLowerCase().compareTo(_s(b['name']).toLowerCase());
    });
    return list;
  }

  void _refresh() => setState(() => _clients = _load());

  Future<void> _save() async {
    // Write the object shape the Rust side uses (peer id -> entry).
    // Writing a list here made the Rust session recorder discard the
    // whole book (and vice versa), losing names/notes.
    final book = <String, dynamic>{};
    for (final c in _clients) {
      final id = _s(c['id']);
      if (id.isEmpty) continue;
      book[id] = {
        'name': _s(c['name']),
        'note': _s(c['note']),
        'last': c['last'] ?? '',
      };
    }
    await bind.mainSetLocalOption(
        key: 'pixel-address-book', value: jsonEncode(book));
    _refresh();
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _header(
          context,
          'Clients',
          onRefresh: _refresh,
          action: OutlinedButton.icon(
            style: OutlinedButton.styleFrom(
              foregroundColor: _pixelIndigo,
              side: const BorderSide(color: _pixelIndigo),
              visualDensity: VisualDensity.compact,
            ),
            icon: const Icon(Icons.person_add_outlined, size: 16),
            label: Text(translate('Add Client')),
            onPressed: () => _editClient(context, null),
          ),
        ),
        Expanded(
          child: _clients.isEmpty
              ? _emptyState(
                  'No clients yet. Add a client to connect with one tap.')
              : ListView.separated(
                  padding: const EdgeInsets.fromLTRB(16, 4, 16, 16),
                  itemCount: _clients.length,
                  separatorBuilder: (_, __) => const SizedBox(height: 8),
                  itemBuilder: (context, i) {
                    final c = _clients[i];
                    final name = _s(c['name']);
                    final id = _s(c['id']);
                    final note = _s(c['note']);
                    final last = _fmtDate(c['last']);
                    final subtitle = <String>[
                      if (id.isNotEmpty) 'ID: $id',
                      if (note.isNotEmpty) note,
                      if (last.isNotEmpty)
                        '${translate('Last session')}: $last',
                    ].join('  •  ');
                    return Container(
                      decoration: _cardDecoration(context),
                      child: ListTile(
                        leading: const CircleAvatar(
                          backgroundColor: _pixelViolet,
                          child: Icon(Icons.person_outline,
                              color: Colors.white, size: 20),
                        ),
                        title: Text(name.isNotEmpty ? name : id,
                            maxLines: 1, overflow: TextOverflow.ellipsis),
                        subtitle: subtitle.isEmpty
                            ? null
                            : Text(subtitle,
                                maxLines: 2,
                                overflow: TextOverflow.ellipsis),
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            IconButton(
                              tooltip: translate('Edit'),
                              icon: const Icon(Icons.edit_outlined,
                                  size: 19, color: _pixelIndigo),
                              onPressed: () => _editClient(context, i),
                            ),
                            IconButton(
                              tooltip: translate('Connect'),
                              icon: const Icon(Icons.play_circle_fill,
                                  size: 24, color: _pixelIndigo),
                              onPressed: id.isEmpty
                                  ? null
                                  : () {
                                      connect(context, id);
                                    },
                            ),
                          ],
                        ),
                        onTap: id.isEmpty
                            ? null
                            : () {
                                connect(context, id);
                              },
                      ),
                    );
                  },
                ),
        ),
      ],
    );
  }

  /// Add (index == null) or edit a client. ID is only editable when adding,
  /// so an existing client's ID (and its history) cannot be changed by typo.
  Future<void> _editClient(BuildContext context, int? index) async {
    final existing = index == null ? null : _clients[index];
    final idCtrl = TextEditingController(text: _s(existing?['id']));
    final nameCtrl = TextEditingController(text: _s(existing?['name']));
    final noteCtrl = TextEditingController(text: _s(existing?['note']));
    var error = '';
    await showDialog<void>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setDlgState) => AlertDialog(
          title: Text(translate(index == null ? 'Add Client' : 'Edit Client')),
          content: SizedBox(
            width: 340,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                TextField(
                  controller: idCtrl,
                  readOnly: index != null,
                  decoration: InputDecoration(
                    labelText: translate('Client ID'),
                    errorText: error.isEmpty ? null : error,
                  ),
                ),
                TextField(
                  controller: nameCtrl,
                  decoration:
                      InputDecoration(labelText: translate('Name')),
                ),
                TextField(
                  controller: noteCtrl,
                  maxLines: 3,
                  decoration:
                      InputDecoration(labelText: translate('Note')),
                ),
              ],
            ),
          ),
          actions: [
            if (index != null)
              TextButton(
                style: TextButton.styleFrom(foregroundColor: Colors.red),
                onPressed: () async {
                  _clients.removeAt(index!);
                  await _save();
                  if (ctx.mounted) Navigator.pop(ctx);
                },
                child: Text(translate('Delete')),
              ),
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: Text(translate('Cancel')),
            ),
            ElevatedButton(
              onPressed: () async {
                final id = idCtrl.text.trim();
                if (id.isEmpty) {
                  setDlgState(() => error = translate('Client ID is required'));
                  return;
                }
                if (index == null) {
                  _clients.add({
                    'id': id,
                    'name': nameCtrl.text.trim(),
                    'note': noteCtrl.text.trim(),
                    'last': '',
                  });
                } else {
                  _clients[index!]['name'] = nameCtrl.text.trim();
                  _clients[index!]['note'] = noteCtrl.text.trim();
                }
                await _save();
                if (ctx.mounted) Navigator.pop(ctx);
                showToast(translate('Saved'));
              },
              child: Text(translate('Save')),
            ),
          ],
        ),
      ),
    );
  }
}
