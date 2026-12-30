import 'dart:async';
import 'dart:io';
import 'dart:convert';

import 'package:auto_size_text/auto_size_text.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'dart:convert' as convert;
import 'package:file_picker/file_picker.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/animated_rotation_widget.dart';
import 'package:flutter_hbb/common/widgets/custom_password.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/pages/connection_page.dart';
import 'package:flutter_hbb/desktop/pages/desktop_setting_page.dart';
import 'package:flutter_hbb/desktop/pages/desktop_tab_page.dart';
import 'package:flutter_hbb/desktop/widgets/update_progress.dart';
import 'package:flutter_hbb/mcp/mcp_manager.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/server_model.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:flutter_hbb/utils/multi_window_manager.dart';
import 'package:flutter_hbb/utils/platform_channel.dart';
import 'package:get/get.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:window_manager/window_manager.dart';
import 'package:window_size/window_size.dart' as window_size;
import '../widgets/button.dart';

class DesktopHomePage extends StatefulWidget {
  const DesktopHomePage({Key? key}) : super(key: key);

  @override
  State<DesktopHomePage> createState() => _DesktopHomePageState();
}

const borderColor = Color(0xFF4F46E5); // Pixel Desk indigo

class _DesktopHomePageState extends State<DesktopHomePage>
    with AutomaticKeepAliveClientMixin, WidgetsBindingObserver {
  final _leftPaneScrollController = ScrollController();

  @override
  bool get wantKeepAlive => true;
  var systemError = '';
  StreamSubscription? _uniLinksSubscription;
  var svcStopped = false.obs;
  var watchIsCanScreenRecording = false;
  var watchIsProcessTrust = false;
  var watchIsInputMonitoring = false;
  var watchIsCanRecordAudio = false;
  Timer? _updateTimer;
  bool isCardClosed = false;

  final RxBool _editHover = false.obs;
  final RxBool _block = false.obs;

  final GlobalKey _childKey = GlobalKey();


  @override
  Widget build(BuildContext context) {
    super.build(context);
    final isIncomingOnly = bind.isIncomingOnly();
    return _buildBlock(
        child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        buildLeftPane(context),
        if (!isIncomingOnly) const VerticalDivider(width: 1),
        if (!isIncomingOnly) Expanded(child: buildRightPane(context)),
      ],
    ));
  }

  Widget _buildBlock({required Widget child}) {
    return buildRemoteBlock(
        block: _block, mask: true, use: canBeBlocked, child: child);
  }

  Widget buildLeftPane(BuildContext context) {
    final isIncomingOnly = bind.isIncomingOnly();
    final isOutgoingOnly = bind.isOutgoingOnly();
    final children = <Widget>[
      if (!isOutgoingOnly) buildPresetPasswordWarning(),
      // Pixel Desk branding: Pixel Web logo top-left of sidebar.
      Padding(
        padding: const EdgeInsets.fromLTRB(20, 18, 16, 6),
        child: Align(
          alignment: Alignment.centerLeft,
          child: loadLogo(),
        ),
      ),
      buildTip(context),
      if (!isOutgoingOnly) buildIDBoard(context),
      if (!isOutgoingOnly) buildPasswordBoard(context),
      if (!isOutgoingOnly) buildCopyIdPasswordButton(context),
      buildProfileButton(context),
      FutureBuilder<Widget>(
        future: Future.value(
            Obx(() => buildHelpCards(stateGlobal.updateUrl.value))),
        builder: (_, data) {
          if (data.hasData) {
            if (isIncomingOnly) {
              if (isInHomePage()) {
                Future.delayed(Duration(milliseconds: 300), () {
                  _updateWindowSize();
                });
              }
            }
            return data.data!;
          } else {
            return const Offstage();
          }
        },
      ),
    ];
    if (isIncomingOnly) {
      children.addAll([
        Divider(),
        OnlineStatusWidget(
          onSvcStatusChanged: () {
            if (isInHomePage()) {
              Future.delayed(Duration(milliseconds: 300), () {
                _updateWindowSize();
              });
            }
          },
        ).marginOnly(bottom: 6, right: 6)
      ]);
    }
    final textColor = Theme.of(context).textTheme.titleLarge?.color;
    return ChangeNotifierProvider.value(
      value: gFFI.serverModel,
      child: Container(
        width: isIncomingOnly ? 280.0 : 260.0,
        color: Theme.of(context).colorScheme.background,
        child: Stack(
          children: [
            Column(
              children: [
                SingleChildScrollView(
                  controller: _leftPaneScrollController,
                  child: Column(
                    key: _childKey,
                    children: children,
                  ),
                ),
                Expanded(child: Container())
              ],
            ),
            if (isOutgoingOnly)
              Positioned(
                bottom: 6,
                left: 12,
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: InkWell(
                    child: Obx(
                      () => Icon(
                        Icons.settings,
                        color: _editHover.value
                            ? textColor
                            : Colors.grey.withOpacity(0.5),
                        size: 22,
                      ),
                    ),
                    onTap: () => {
                      if (DesktopSettingPage.tabKeys.isNotEmpty)
                        {
                          DesktopSettingPage.switch2page(
                              DesktopSettingPage.tabKeys[0])
                        }
                    },
                    onHover: (value) => _editHover.value = value,
                  ),
                ),
              )
          ],
        ),
      ),
    );
  }

  buildRightPane(BuildContext context) {
    // Original layout. Sessions/Clients live as icons in the peer tab
    // icon row inside ConnectionPage (see peer_tab_page.dart).
    return Container(
      color: Theme.of(context).scaffoldBackgroundColor,
      child: ConnectionPage(),
    );
  }

  // Pixel Desk: small copy icon beside the ID / password line.
  Widget _smallCopyButton(String Function() getText, String tooltip) {
    return IconButton(
      tooltip: translate(tooltip),
      constraints: const BoxConstraints.tightFor(width: 32, height: 32),
      padding: EdgeInsets.zero,
      icon: const Icon(Icons.content_copy_rounded,
          size: 17, color: MyTheme.accent),
      onPressed: () {
        // Read at press time: the ID/password may change after build.
        Clipboard.setData(ClipboardData(text: getText()));
        showToast(translate('Copied'));
      },
    );
  }

  buildIDBoard(BuildContext context) {
    final model = gFFI.serverModel;
    return Container(
      margin: const EdgeInsets.only(left: 20, right: 11),
      height: 57,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.baseline,
        textBaseline: TextBaseline.alphabetic,
        children: [
          Container(
            width: 3,
            decoration: BoxDecoration(
                color: MyTheme.accent,
                borderRadius: BorderRadius.circular(2)),
          ).marginOnly(top: 5),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.only(left: 7),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Container(
                    height: 25,
                    child: Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          translate("ID"),
                          style: TextStyle(
                              fontSize: 14,
                              color: Theme.of(context)
                                  .textTheme
                                  .titleLarge
                                  ?.color
                                  ?.withOpacity(0.5)),
                        ).marginOnly(top: 5),
                        buildPopupMenu(context)
                      ],
                    ),
                  ),
                  Flexible(
                    child: Row(
                      children: [
                        Expanded(
                          child: GestureDetector(
                            onDoubleTap: () {
                              Clipboard.setData(
                                  ClipboardData(text: model.serverId.text));
                              showToast(translate("Copied"));
                            },
                            child: TextFormField(
                              controller: model.serverId,
                              readOnly: true,
                              decoration: InputDecoration(
                                border: InputBorder.none,
                                contentPadding:
                                    EdgeInsets.only(top: 10, bottom: 10),
                              ),
                              style: TextStyle(
                                fontSize: 22,
                                fontWeight: FontWeight.w600,
                                letterSpacing: 0.5,
                              ),
                            ).workaroundFreezeLinuxMint(),
                          ),
                        ),
                        _smallCopyButton(() => model.serverId.text, 'Copy ID'),
                      ],
                    ),
                  )
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget buildPopupMenu(BuildContext context) {
    final textColor = Theme.of(context).textTheme.titleLarge?.color;
    RxBool hover = false.obs;
    return InkWell(
      onTap: DesktopTabPage.onAddSetting,
      child: Tooltip(
        message: translate('Settings'),
        child: Obx(
          () => CircleAvatar(
            radius: 15,
            backgroundColor: hover.value
                ? Theme.of(context).scaffoldBackgroundColor
                : Theme.of(context).colorScheme.background,
            child: Icon(
              Icons.more_vert_outlined,
              size: 20,
              color: hover.value ? textColor : textColor?.withOpacity(0.5),
            ),
          ),
        ),
      ),
      onHover: (value) => hover.value = value,
    );
  }

  buildPasswordBoard(BuildContext context) {
    return ChangeNotifierProvider.value(
        value: gFFI.serverModel,
        child: Consumer<ServerModel>(
          builder: (context, model, child) {
            return buildPasswordBoard2(context, model);
          },
        ));
  }

  buildPasswordBoard2(BuildContext context, ServerModel model) {
    RxBool refreshHover = false.obs;
    RxBool editHover = false.obs;
    final textColor = Theme.of(context).textTheme.titleLarge?.color;
    final showOneTime = model.approveMode != 'click' &&
        model.verificationMethod != kUsePermanentPassword;
    return Container(
      margin: EdgeInsets.only(left: 20.0, right: 16, top: 13, bottom: 13),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.baseline,
        textBaseline: TextBaseline.alphabetic,
        children: [
          Container(
            width: 3,
            height: 52,
            decoration: BoxDecoration(
                color: MyTheme.button,
                borderRadius: BorderRadius.circular(2)),
          ),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.only(left: 7),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  AutoSizeText(
                    translate("One-time Password"),
                    style: TextStyle(
                        fontSize: 14, color: textColor?.withOpacity(0.5)),
                    maxLines: 1,
                  ),
                  Row(
                    children: [
                      Expanded(
                        child: GestureDetector(
                          onDoubleTap: () {
                            if (showOneTime) {
                              Clipboard.setData(
                                  ClipboardData(text: model.serverPasswd.text));
                              showToast(translate("Copied"));
                            }
                          },
                          child: TextFormField(
                            controller: model.serverPasswd,
                            readOnly: true,
                            decoration: InputDecoration(
                              border: InputBorder.none,
                              contentPadding:
                                  EdgeInsets.only(top: 14, bottom: 10),
                            ),
                            style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600, letterSpacing: 0.4),
                          ).workaroundFreezeLinuxMint(),
                        ),
                      ),
                      _smallCopyButton(
                          () => model.serverPasswd.text, 'Copy Password')
                          .marginOnly(right: 4, top: 4),
                      if (showOneTime)
                        AnimatedRotationWidget(
                          onPressed: () => bind.mainUpdateTemporaryPassword(),
                          child: Tooltip(
                            message: translate('Refresh Password'),
                            child: Obx(() => RotatedBox(
                                quarterTurns: 2,
                                child: Icon(
                                  Icons.refresh,
                                  color: refreshHover.value
                                      ? textColor
                                      : Color(0xFFDDDDDD),
                                  size: 22,
                                ))),
                          ),
                          onHover: (value) => refreshHover.value = value,
                        ).marginOnly(right: 8, top: 4),
                      if (!bind.isDisableSettings())
                        InkWell(
                          child: Tooltip(
                            message: translate('Change Password'),
                            child: Obx(
                              () => Icon(
                                Icons.edit,
                                color: editHover.value
                                    ? textColor
                                    : Color(0xFFDDDDDD),
                                size: 22,
                              ).marginOnly(right: 8, top: 4),
                            ),
                          ),
                          onTap: () => DesktopSettingPage.switch2page(
                              SettingsTabKey.safety),
                          onHover: (value) => editHover.value = value,
                        ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  // Pixel Desk: one click copies both ID and one-time password.
  buildCopyIdPasswordButton(BuildContext context) {
    final model = gFFI.serverModel;
    return Padding(
      padding: const EdgeInsets.only(left: 20.0, right: 16, top: 4, bottom: 8),
      child: SizedBox(width: double.infinity, height: 40, child: OutlinedButton.icon(
        style: OutlinedButton.styleFrom(
          foregroundColor: MyTheme.accent,
          side: const BorderSide(color: MyTheme.accent),
          backgroundColor: Colors.white,
          shape:
              RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
        ),
        icon: const Icon(Icons.copy_all_rounded, size: 18),
        label: FittedBox(fit: BoxFit.scaleDown, child: Text(translate('Copy ID & Password'), maxLines: 1, softWrap: false, style: const TextStyle(height: 1.0))),
        onPressed: () {
          Clipboard.setData(ClipboardData(
              text:
                  'ID: ${model.serverId.text}\nPassword: ${model.serverPasswd.text}'));
          showToast(translate('Copied'));
        },
      )),
    );
  }

  // Pixel Desk profile: name/company/logo shown on the client side.
  buildProfileButton(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(left: 20.0, right: 16, top: 0, bottom: 8),
      child: SizedBox(width: double.infinity, height: 40, child: OutlinedButton.icon(
        style: OutlinedButton.styleFrom(alignment: Alignment.center),
        icon: const Icon(Icons.account_circle_outlined, size: 18),
        label: FittedBox(fit: BoxFit.scaleDown, child: Text(translate('My Profile'), maxLines: 1, softWrap: false, style: const TextStyle(height: 1.0))),
        onPressed: () => _showProfileDialog(context),
      )),
    );
  }

  // Pixel Desk: signed automatic update check against GitHub releases.
  // No manual button: checks silently at startup and periodically;
  // a dialog appears only when a *verified* update is available.
  //
  // Trust model: the release must carry `update-manifest.json` and
  // `update-manifest.json.sig` (base64 Ed25519 signature over the exact
  // manifest bytes). The manifest pins version + installer URL + size +
  // SHA-256. Signature is verified against the pinned public key below
  // before any manifest field is trusted; the downloaded installer is
  // launched only if its size and SHA-256 match the signed manifest.
  // Downgrades (manifest version <= current, or != release tag) and
  // unsigned/unverifiable releases are rejected. The stock RustDesk
  // updater is disabled for Pixel Desk (see desktop_setting_page).
  //
  // PLACEHOLDER KEY (2026-12-30): generated for this fix; the private
  // key exists only outside the repo and MUST be moved to a GitHub
  // Actions secret + the owner's backup before the first signed
  // release. If it is lost, rotate this constant in a manually
  // installed build. Never commit the private key.
  static const String _pixelUpdatePublicKeyB64 =
      'cRg4k1vF/X77AVlT6hCNNNHfIMNHin8/+FWrP8twWd4=';
  static bool _pixelUpdateChecked = false;

  bool _isNewerVersion(String latest, String current) {
    List<int> parse(String v) {
      v = v.trim();
      if (v.startsWith('v') || v.startsWith('V')) v = v.substring(1);
      v = v.split('-').first.split('+').first;
      return v
          .split('.')
          .map((part) =>
              int.tryParse(part.replaceAll(RegExp(r'[^0-9]'), '')) ?? 0)
          .toList();
    }

    final a = parse(latest);
    final b = parse(current);
    final len = a.length > b.length ? a.length : b.length;
    for (var i = 0; i < len; i++) {
      final av = i < a.length ? a[i] : 0;
      final bv = i < b.length ? b[i] : 0;
      if (av != bv) return av > bv;
    }
    return false;
  }

  bool _sameVersion(String a, String b) =>
      !_isNewerVersion(a, b) && !_isNewerVersion(b, a);

  // Only ever download from this project's own GitHub release assets,
  // whatever the API/manifest contains.
  bool _isPixelDeskReleaseAssetUrl(String url) {
    final uri = Uri.tryParse(url);
    return uri != null &&
        uri.scheme == 'https' &&
        uri.host == 'github.com' &&
        uri.path.startsWith('/Shanto427/Pixel-Desk/releases/download/');
  }

  // --- Ed25519 verification (pure Dart; package:crypto has SHA-512
  // but no Ed25519, and no Ed25519 package is in pubspec) ---
  // Checks [S]B == R + [H(R||A||M)]A with S < L, canonical y < q.
  bool _ed25519Verify(List<int> sig, List<int> msg, List<int> pk) {
    if (sig.length != 64 || pk.length != 32) return false;
    final q = (BigInt.one << 255) - BigInt.from(19);
    final l = (BigInt.one << 252) +
        BigInt.parse('27742317777372353535851937790883648493');
    BigInt mod(BigInt x) => x % q;
    BigInt inv(BigInt x) => x.modPow(q - BigInt.two, q);
    final d = mod(-BigInt.from(121665) * inv(BigInt.from(121666)));
    final i2 = BigInt.two.modPow((q - BigInt.one) ~/ BigInt.from(4), q);

    BigInt decodeInt(List<int> bytes) {
      var v = BigInt.zero;
      for (var i = bytes.length - 1; i >= 0; i--) {
        v = (v << 8) | BigInt.from(bytes[i] & 0xff);
      }
      return v;
    }

    // Returns [x, y] or null for a non-canonical / off-curve encoding.
    List<BigInt>? decodePoint(List<int> bytes) {
      final y = decodeInt(bytes) & ((BigInt.one << 255) - BigInt.one);
      if (y >= q) return null;
      final sign = (bytes[31] >> 7) & 1;
      final yy = mod(y * y);
      final xx = mod((yy - BigInt.one) * inv(mod(d * yy + BigInt.one)));
      var x = xx.modPow((q + BigInt.from(3)) ~/ BigInt.from(8), q);
      if (mod(x * x - xx) != BigInt.zero) x = mod(x * i2);
      if (mod(x * x - xx) != BigInt.zero) return null;
      if ((x & BigInt.one).toInt() != sign) x = q - x;
      return [x, y];
    }

    List<BigInt> add(List<BigInt> p, List<BigInt> r) {
      final t = mod(d * p[0] * r[0] * p[1] * r[1]);
      return [
        mod((p[0] * r[1] + r[0] * p[1]) * inv(mod(BigInt.one + t))),
        mod((p[1] * r[1] + p[0] * r[0]) * inv(mod(BigInt.one - t))),
      ];
    }

    List<BigInt> scalarmult(List<BigInt> p, BigInt e) {
      var result = [BigInt.zero, BigInt.one];
      var addend = p;
      var bits = e;
      while (bits > BigInt.zero) {
        if ((bits & BigInt.one) == BigInt.one) result = add(result, addend);
        addend = add(addend, addend);
        bits = bits >> 1;
      }
      return result;
    }

    try {
      final rPoint = decodePoint(sig.sublist(0, 32));
      final aPoint = decodePoint(pk);
      if (rPoint == null || aPoint == null) return false;
      final sValue = decodeInt(sig.sublist(32, 64));
      if (sValue >= l) return false;
      final by = mod(BigInt.from(4) * inv(BigInt.from(5)));
      final base = decodePoint(_ed25519EncodeY(by, false));
      if (base == null) return false;
      final h = decodeInt(
              sha512.convert([...sig.sublist(0, 32), ...pk, ...msg]).bytes) %
          l;
      final left = scalarmult(base, sValue);
      final right = add(rPoint, scalarmult(aPoint, h));
      return left[0] == right[0] && left[1] == right[1];
    } catch (_) {
      return false;
    }
  }

  // Little-endian encoding of y with the x sign bit; used only to
  // reconstruct the Ed25519 base point (y = 4/5, even x).
  List<int> _ed25519EncodeY(BigInt y, bool xOdd) {
    final bytes = List<int>.filled(32, 0);
    var v = y;
    for (var i = 0; i < 32; i++) {
      bytes[i] = (v & BigInt.from(0xff)).toInt();
      v = v >> 8;
    }
    if (xOdd) bytes[31] |= 0x80;
    return bytes;
  }

  Future<List<int>?> _fetchUpdateBytes(String url, int maxBytes) async {
    if (!_isPixelDeskReleaseAssetUrl(url)) return null;
    final client = HttpClient();
    try {
      final request =
          await client.getUrl(Uri.parse(url)).timeout(const Duration(seconds: 30));
      request.headers.set(HttpHeaders.userAgentHeader, 'Pixel Desk');
      final response =
          await request.close().timeout(const Duration(seconds: 30));
      if (response.statusCode != 200) return null;
      final bytes = <int>[];
      await for (final chunk in response) {
        bytes.addAll(chunk);
        if (bytes.length > maxBytes) return null;
      }
      return bytes;
    } catch (_) {
      return null;
    } finally {
      client.close(force: true);
    }
  }

  Future<void> _checkForUpdate(BuildContext context,
      {bool silent = false}) async {
    String title = translate('Update');
    String message;
    String? downloadUrl;
    String downloadTag = '';
    int downloadSize = 0;
    String downloadSha256 = '';
    bool updateAvailable = false;
    final client = HttpClient();
    try {
      final current = (await bind.mainGetVersion()).trim();
      final request = await client
          .getUrl(Uri.parse(
              'https://api.github.com/repos/Shanto427/Pixel-Desk/releases/latest'))
          .timeout(const Duration(seconds: 15));
      request.headers.set(HttpHeaders.userAgentHeader, 'Pixel Desk');
      request.headers.set(HttpHeaders.acceptHeader,
          'application/vnd.github+json');
      final response =
          await request.close().timeout(const Duration(seconds: 15));
      final body = await response.transform(utf8.decoder).join();
      if (response.statusCode == 404) {
        message =
            '${translate('No release has been published yet.')}\n\n'
            '${translate('Current version')}: $current';
      } else if (response.statusCode != 200) {
        message =
            '${translate('Could not check for updates.')} '
            '(HTTP ${response.statusCode})';
      } else {
        final data = jsonDecode(body);
        final tag = (data is Map ? '${data['tag_name'] ?? ''}' : '').trim();
        if (tag.isNotEmpty && _isNewerVersion(tag, current)) {
          // A newer tag alone proves nothing: require the signed
          // manifest before offering any download.
          final assets = data is Map ? data['assets'] : null;
          String? manifestUrl;
          String? signatureUrl;
          if (assets is List) {
            for (final asset in assets) {
              if (asset is! Map) continue;
              final assetName = '${asset['name'] ?? ''}';
              final assetUrl = '${asset['browser_download_url'] ?? ''}';
              if (!_isPixelDeskReleaseAssetUrl(assetUrl)) continue;
              if (assetName == 'update-manifest.json') manifestUrl = assetUrl;
              if (assetName == 'update-manifest.json.sig') {
                signatureUrl = assetUrl;
              }
            }
          }
          final manifestBytes = manifestUrl == null
              ? null
              : await _fetchUpdateBytes(manifestUrl, 64 * 1024);
          final signatureBytes = signatureUrl == null
              ? null
              : await _fetchUpdateBytes(signatureUrl, 4 * 1024);
          var verified = false;
          if (manifestBytes != null && signatureBytes != null) {
            try {
              final sig = base64Decode(utf8.decode(signatureBytes).trim());
              final pk = base64Decode(_pixelUpdatePublicKeyB64);
              if (_ed25519Verify(sig, manifestBytes, pk)) {
                final manifest = jsonDecode(utf8.decode(manifestBytes));
                if (manifest is Map) {
                  final version = '${manifest['version'] ?? ''}'.trim();
                  final url = '${manifest['url'] ?? ''}'.trim();
                  final sha = '${manifest['sha256'] ?? ''}'.trim().toLowerCase();
                  final size = manifest['size'];
                  // No downgrade, manifest must describe this release,
                  // installer must be our own release asset.
                  if (_isNewerVersion(version, current) &&
                      _sameVersion(version, tag) &&
                      _isPixelDeskReleaseAssetUrl(url) &&
                      RegExp(r'^[0-9a-f]{64}$').hasMatch(sha) &&
                      size is int &&
                      size > 0) {
                    verified = true;
                    downloadUrl = url;
                    downloadTag = tag;
                    downloadSize = size;
                    downloadSha256 = sha;
                  }
                }
              }
            } catch (_) {
              verified = false;
            }
          }
          if (verified) {
            updateAvailable = true;
            title = translate('Update available');
            message = '${translate('A new version is available')}: $tag\n\n'
                '${translate('Current version')}: $current\n'
                '${translate('Latest version')}: $tag';
          } else {
            // Fail closed: never offer an unsigned/unverifiable update.
            message = translate(
                'An update was found but its signature could not be '
                'verified, so it was not offered.');
          }
        } else if (tag.isNotEmpty) {
          message = '${translate('You are using the latest version.')}\n\n'
              '${translate('Current version')}: $current';
        } else {
          message = translate('Could not check for updates.');
        }
      }
    } catch (e) {
      message = '${translate('Could not check for updates.')}\n\n$e';
    } finally {
      client.close(force: true);
    }
    // Startup check: stay silent unless a verified update is on offer.
    if (silent && !updateAvailable) return;
    if (!context.mounted) return;
    await showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(title),
        content: SizedBox(width: 360, child: Text(message)),
        actions: [
          TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: Text(translate('Close'))),
          if (downloadUrl != null)
            ElevatedButton(
              onPressed: () {
                Navigator.pop(ctx);
                if (context.mounted) {
                  _downloadAndLaunchUpdate(context, downloadUrl!,
                      downloadTag, downloadSize, downloadSha256);
                }
              },
              child: Text(translate('Download & install')),
            ),
        ],
      ),
    );
  }

  // Downloads the signed-manifest installer to the temp folder with a
  // progress dialog, verifies size + SHA-256 against the signed
  // manifest, and only then launches it. Any mismatch deletes the
  // file and nothing runs.
  Future<void> _downloadAndLaunchUpdate(BuildContext context, String url,
      String tag, int expectedSize, String expectedSha256) async {
    if (!_isPixelDeskReleaseAssetUrl(url) ||
        expectedSize <= 0 ||
        !RegExp(r'^[0-9a-f]{64}$').hasMatch(expectedSha256)) {
      return;
    }
    double? progress;
    String? error;
    bool started = false;
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setDlgState) {
          if (!started) {
            started = true;
            Future.microtask(() async {
              final client = HttpClient();
              try {
                final safeTag = tag.replaceAll(RegExp(r'[^A-Za-z0-9._-]'), '_');
                final file = File(
                    '${Directory.systemTemp.path}${Platform.pathSeparator}Pixel-Desk-update-$safeTag.exe');
                final request = await client
                    .getUrl(Uri.parse(url))
                    .timeout(const Duration(seconds: 30));
                request.headers.set(HttpHeaders.userAgentHeader, 'Pixel Desk');
                final response =
                    await request.close().timeout(const Duration(seconds: 30));
                if (response.statusCode != 200) {
                  throw Exception('HTTP ${response.statusCode}');
                }
                final total = response.contentLength > 0
                    ? response.contentLength
                    : expectedSize;
                var received = 0;
                var shownPercent = -1;
                final digestSink = _PixelDigestSink();
                final hashInput = sha256.startChunkedConversion(digestSink);
                final sink = file.openWrite();
                try {
                  await for (final chunk in response) {
                    sink.add(chunk);
                    hashInput.add(chunk);
                    received += chunk.length;
                    if (total > 0) {
                      final percent = received * 100 ~/ total;
                      if (percent != shownPercent && ctx.mounted) {
                        shownPercent = percent;
                        setDlgState(() => progress = received / total);
                      }
                    }
                  }
                } finally {
                  await sink.close();
                  hashInput.close();
                }
                final actualSha256 = digestSink.value?.toString() ?? '';
                if (received != expectedSize ||
                    actualSha256 != expectedSha256) {
                  await file.delete().catchError((_) => file);
                  throw Exception(translate(
                      'Update verification failed. The downloaded file '
                      'was deleted and not run.'));
                }
                await Process.start(file.path, [],
                    mode: ProcessStartMode.detached);
                if (ctx.mounted) Navigator.pop(ctx);
                showToast(translate('Installer started'));
              } catch (e) {
                if (ctx.mounted) {
                  setDlgState(() => error =
                      '${translate('Could not download the update.')}\n\n$e');
                }
              } finally {
                client.close(force: true);
              }
            });
          }
          return AlertDialog(
            title: Text(translate('Downloading update')),
            content: SizedBox(
              width: 360,
              child: error != null
                  ? Text(error!)
                  : Column(mainAxisSize: MainAxisSize.min, children: [
                      LinearProgressIndicator(value: progress),
                      const SizedBox(height: 12),
                      Text(progress == null
                          ? translate('Connecting...')
                          : '${(progress! * 100).toStringAsFixed(0)}%'),
                    ]),
            ),
            actions: [
              if (error != null)
                TextButton(
                    onPressed: () => Navigator.pop(ctx),
                    child: Text(translate('Close'))),
            ],
          );
        },
      ),
    );
  }

  void _showProfileDialog(BuildContext context) {
    final nameCtrl = TextEditingController(
        text: bind.mainGetLocalOption(key: 'pixel-profile-name'));
    final companyCtrl = TextEditingController(
        text: bind.mainGetLocalOption(key: 'pixel-profile-company'));
    final phoneCtrl = TextEditingController(
        text: bind.mainGetLocalOption(key: 'pixel-profile-phone'));
    String logoData = bind.mainGetLocalOption(key: 'pixel-profile-logo');
    final privacyTextCtrl = TextEditingController(
        text: bind.mainGetLocalOption(key: 'pixel-privacy-text'));
    // Empty = default Pixel Web logo on the blurred privacy screen.
    String privacyLogoData =
        bind.mainGetLocalOption(key: 'pixel-privacy-logo');
    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setDlgState) => AlertDialog(
          title: Text(translate('My Profile')),
          content: SizedBox(
            width: 380,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                  maxHeight: MediaQuery.of(ctx).size.height * 0.75),
              child: SingleChildScrollView(
                child: Column(mainAxisSize: MainAxisSize.min, children: [
              if (logoData.startsWith('data:image/'))
                Padding(
                  padding: const EdgeInsets.only(bottom: 12),
                  child: Image.memory(
                      convert.base64Decode(logoData.split(',').last),
                      height: 64),
                ),
              OutlinedButton.icon(
                icon: const Icon(Icons.image_outlined),
                label: Text(translate('Choose Logo')),
                onPressed: () async {
                  final result = await FilePicker.platform.pickFiles(
                      type: FileType.image, withData: true);
                  final bytes = result?.files.single.bytes;
                  if (bytes != null) {
                    setDlgState(() => logoData =
                        'data:image/png;base64,${convert.base64Encode(bytes)}');
                  }
                },
              ),
              const SizedBox(height: 16),
              // Label above each field (not floating) with clear spacing,
              // so fields never overlap each other.
              ...[
                (nameCtrl, 'Display Name', null),
                (companyCtrl, 'Company', null),
                (phoneCtrl, 'Phone / WhatsApp', null),
                (privacyTextCtrl, 'Privacy status text', 'Work in progress'),
              ].expand((f) => [
                    Align(
                      alignment: Alignment.centerLeft,
                      child: Text(translate(f.$2),
                          style: Theme.of(ctx).textTheme.bodySmall),
                    ),
                    const SizedBox(height: 6),
                    TextField(
                      controller: f.$1,
                      decoration: InputDecoration(
                        hintText: f.$3,
                        isDense: false,
                        border: const OutlineInputBorder(),
                        contentPadding: const EdgeInsets.symmetric(
                            horizontal: 12, vertical: 14),
                      ),
                    ),
                    const SizedBox(height: 14),
                  ]),
              const SizedBox(height: 16),
              const Divider(height: 1),
              const SizedBox(height: 12),
              Align(
                alignment: Alignment.centerLeft,
                child: Text(translate('Privacy logo'),
                    style: Theme.of(ctx).textTheme.titleSmall),
              ),
              const SizedBox(height: 8),
              if (privacyLogoData.startsWith('data:image/'))
                Padding(
                  padding: const EdgeInsets.only(bottom: 12),
                  child: Image.memory(
                      convert.base64Decode(privacyLogoData.split(',').last),
                      height: 64,
                      errorBuilder: (_, __, ___) => const SizedBox.shrink()),
                ),
              Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  OutlinedButton.icon(
                    icon: const Icon(Icons.image_outlined),
                    label: Text(translate('Choose Privacy Logo')),
                    onPressed: () async {
                      final result = await FilePicker.platform
                          .pickFiles(type: FileType.image, withData: true);
                      final bytes = result?.files.single.bytes;
                      if (bytes != null) {
                        setDlgState(() => privacyLogoData =
                            'data:image/png;base64,${convert.base64Encode(bytes)}');
                      }
                    },
                  ),
                  if (privacyLogoData.isNotEmpty)
                    TextButton(
                      onPressed: () =>
                          setDlgState(() => privacyLogoData = ''),
                      child: Text(translate('Use default')),
                    ),
                ],
              ),
              const SizedBox(height: 8),
              Text(
                translate(
                    'Shown on the blurred privacy screen. Leave empty to use the Pixel Web logo.'),
                style: Theme.of(ctx).textTheme.bodySmall,
              ),
              const SizedBox(height: 8),
              Text(
                translate(
                    'This name, company and logo will be shown on the client side when connected.'),
                style: Theme.of(ctx).textTheme.bodySmall,
              ),
            ])),
            ),
          ),
          actions: [
            TextButton(
                onPressed: () => Navigator.pop(ctx),
                child: Text(translate('Cancel'))),
            ElevatedButton(
              onPressed: () async {
                await bind.mainSetLocalOption(
                    key: 'pixel-profile-name', value: nameCtrl.text.trim());
                await bind.mainSetLocalOption(
                    key: 'pixel-profile-company',
                    value: companyCtrl.text.trim());
                await bind.mainSetLocalOption(
                    key: 'pixel-profile-phone', value: phoneCtrl.text.trim());
                await bind.mainSetLocalOption(
                    key: 'pixel-profile-logo', value: logoData);
                await bind.mainSetLocalOption(
                    key: 'pixel-privacy-text',
                    value: privacyTextCtrl.text.trim());
                await bind.mainSetLocalOption(
                    key: 'pixel-privacy-logo', value: privacyLogoData);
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

  buildTip(BuildContext context) {
    final isOutgoingOnly = bind.isOutgoingOnly();
    return Padding(
      padding:
          const EdgeInsets.only(left: 20.0, right: 16, top: 16.0, bottom: 5),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.start,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Column(
            children: [
              if (!isOutgoingOnly)
                Align(
                  alignment: Alignment.centerLeft,
                  child: Text(
                    translate("Your Desktop"),
                    style: Theme.of(context).textTheme.titleLarge,
                  ),
                ),
            ],
          ),
          SizedBox(
            height: 10.0,
          ),
          if (!isOutgoingOnly)
            Text(
              translate("desk_tip"),
              overflow: TextOverflow.clip,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          if (isOutgoingOnly)
            Text(
              translate("outgoing_only_desk_tip"),
              overflow: TextOverflow.clip,
              style: Theme.of(context).textTheme.bodySmall,
            ),
        ],
      ),
    );
  }

  Widget buildHelpCards(String updateUrl) {
    if (isWindows &&
        !bind.isDisableInstallation() &&
        bind.mainIsInstalled() &&
        !bind.isOutgoingOnly() &&
        !mainGetBoolOptionSync(kOptionStopService) &&
        !bind.mainIsInstalledDaemon(prompt: false)) {
      return buildInstallCard("", "install_daemon_tip", "Install", () async {
        await rustDeskWinManager.closeAllSubWindows();
        await start_service(true);
      });
    }
    if (systemError.isNotEmpty) {
      return buildInstallCard("", systemError, "", () {});
    }

    if (isWindows && !bind.isDisableInstallation()) {
      if (!bind.mainIsInstalled()) {
        return buildInstallCard(
            "", bind.isOutgoingOnly() ? "" : "install_tip", "Install",
            () async {
          await rustDeskWinManager.closeAllSubWindows();
          bind.mainGotoInstall();
        });
      } else if (bind.mainIsInstalledLowerVersion()) {
        return buildInstallCard(
            "Status", "Your installation is lower version.", "Click to upgrade",
            () async {
          await rustDeskWinManager.closeAllSubWindows();
          bind.mainUpdateMe();
        });
      }
    } else if (isMacOS) {
      final isOutgoingOnly = bind.isOutgoingOnly();
      if (!(isOutgoingOnly || bind.mainIsCanScreenRecording(prompt: false))) {
        return buildInstallCard("Permissions", "config_screen", "Configure",
            () async {
          bind.mainIsCanScreenRecording(prompt: true);
          // macOS shows the request prompt only once per app, so later
          // presses would do nothing without opening the settings pane.
          launchUrl(Uri.parse(
              'x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture'));
          watchIsCanScreenRecording = true;
        }, help: 'Help', link: translate("doc_mac_permission"));
      } else if (!isOutgoingOnly && !bind.mainIsProcessTrusted(prompt: false)) {
        return buildInstallCard("Permissions", "config_acc", "Configure",
            () async {
          bind.mainIsProcessTrusted(prompt: true);
          watchIsProcessTrust = true;
        }, help: 'Help', link: translate("doc_mac_permission"));
      } else if (!bind.mainIsCanInputMonitoring(prompt: false)) {
        return buildInstallCard("Permissions", "config_input", "Configure",
            () async {
          bind.mainIsCanInputMonitoring(prompt: true);
          watchIsInputMonitoring = true;
        }, help: 'Help', link: translate("doc_mac_permission"));
      } else if (!isOutgoingOnly &&
          !svcStopped.value &&
          bind.mainIsInstalled() &&
          !bind.mainIsInstalledDaemon(prompt: false)) {
        return buildInstallCard("", "install_daemon_tip", "Install", () async {
          bind.mainIsInstalledDaemon(prompt: true);
        });
      }
      //// Disable microphone configuration for macOS. We will request the permission when needed.
      // else if ((await osxCanRecordAudio() !=
      //     PermissionAuthorizeType.authorized)) {
      //   return buildInstallCard("Permissions", "config_microphone", "Configure",
      //       () async {
      //     osxRequestAudio();
      //     watchIsCanRecordAudio = true;
      //   });
      // }
    } else if (isLinux) {
      if (bind.isOutgoingOnly()) {
        return Container();
      }
      final LinuxCards = <Widget>[];
      final drmSupported = bind.mainIsInstalled() &&
          bind.mainGetCommonSync(key: 'is-drm-capture-supported') == 'true';
      if (drmSupported && mainGetBoolOptionSync(kOptionAllowDrmCapture)) {
        // DRM capture reaches the session and the login screen: no warning.
      } else if (drmSupported &&
          !isOptionFixed(kOptionAllowDrmCapture) &&
          !bind.isDisableSettings()) {
        final currentIsWayland = bind.mainCurrentIsWayland();
        if (currentIsWayland || bind.mainIsLoginWayland()) {
          LinuxCards.add(buildInstallCard(
              "Warning",
              currentIsWayland ? "wayland-drm-tip" : "login-wayland-drm-tip",
              "Enable", () async {
            await mainSetBoolOption(kOptionAllowDrmCapture, true);
            setState(() {});
          },
              marginTop: LinuxCards.isEmpty ? 20.0 : 5.0,
              help: 'Help',
              link: currentIsWayland
                  ? 'https://rustdesk.com/docs/en/client/linux/#x11-required'
                  : 'https://rustdesk.com/docs/en/client/linux/#login-screen'));
        }
      } else if (bind.mainCurrentIsWayland()) {
        LinuxCards.add(buildInstallCard(
            "Warning", "wayland_experiment_tip", "", () async {},
            marginTop: LinuxCards.isEmpty ? 20.0 : 5.0,
            help: 'Help',
            link: 'https://rustdesk.com/docs/en/client/linux/#x11-required'));
      } else if (bind.mainIsLoginWayland()) {
        LinuxCards.add(buildInstallCard("Warning",
            "Login screen using Wayland is not supported", "", () async {},
            marginTop: LinuxCards.isEmpty ? 20.0 : 5.0,
            help: 'Help',
            link: 'https://rustdesk.com/docs/en/client/linux/#login-screen'));
      }
      if (LinuxCards.isNotEmpty) {
        return Column(
          children: LinuxCards,
        );
      }
    }
    if (bind.isIncomingOnly()) {
      final quitButtonText =
          bind.mainGetBuildinOption(key: kOptionQuitButtonText).trim();
      return Align(
        alignment: Alignment.centerRight,
        child: OutlinedButton(
          onPressed: () {
            SystemNavigator.pop(); // Close the application
            // https://github.com/flutter/flutter/issues/66631
            if (isWindows) {
              exit(0);
            }
          },
          child: Text(quitButtonText.isEmpty ? translate('Quit') : quitButtonText),
        ),
      ).marginAll(14);
    }
    return Container();
  }

  Widget buildInstallCard(String title, String content, String btnText,
      GestureTapCallback onPressed,
      {double marginTop = 20.0,
      String? help,
      String? link,
      bool? closeButton,
      String? closeOption}) {
    if (bind.mainGetBuildinOption(key: kOptionHideHelpCards) == 'Y' &&
        content != 'install_daemon_tip') {
      return const SizedBox();
    }
    void closeCard() async {
      if (closeOption != null) {
        await bind.mainSetLocalOption(key: closeOption, value: 'N');
        if (bind.mainGetLocalOption(key: closeOption) == 'N') {
          setState(() {
            isCardClosed = true;
          });
        }
      } else {
        setState(() {
          isCardClosed = true;
        });
      }
    }

    return Stack(
      children: [
        Container(
          margin: EdgeInsets.fromLTRB(
              0, marginTop, 0, bind.isIncomingOnly() ? marginTop : 0),
          child: Container(
              decoration: BoxDecoration(
                  gradient: LinearGradient(
                begin: Alignment.centerLeft,
                end: Alignment.centerRight,
                colors: [
                  Color(0xFF4F46E5), // Pixel Desk indigo
                  Color(0xFF7C3AED), // Pixel Desk violet
                ],
              )),
              padding: EdgeInsets.all(20),
              child: Column(
                  mainAxisAlignment: MainAxisAlignment.start,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: (title.isNotEmpty
                          ? <Widget>[
                              Center(
                                  child: Text(
                                translate(title),
                                style: TextStyle(
                                    color: Colors.white,
                                    fontWeight: FontWeight.bold,
                                    fontSize: 15),
                              ).marginOnly(bottom: 6)),
                            ]
                          : <Widget>[]) +
                      <Widget>[
                        if (content.isNotEmpty)
                          Text(
                            translate(content),
                            style: TextStyle(
                                height: 1.5,
                                color: Colors.white,
                                fontWeight: FontWeight.normal,
                                fontSize: 13),
                          ).marginOnly(bottom: 20)
                      ] +
                      (btnText.isNotEmpty
                          ? <Widget>[
                              Row(
                                  mainAxisAlignment: MainAxisAlignment.center,
                                  children: [
                                    FixedWidthButton(
                                      width: 150,
                                      padding: 8,
                                      isOutline: true,
                                      text: translate(btnText),
                                      textColor: Colors.white,
                                      borderColor: Colors.white,
                                      textSize: 20,
                                      radius: 10,
                                      onTap: onPressed,
                                    )
                                  ])
                            ]
                          : <Widget>[]) +
                      (help != null
                          ? <Widget>[
                              Center(
                                  child: InkWell(
                                      onTap: () async =>
                                          await launchUrl(Uri.parse(link!)),
                                      child: Text(
                                        translate(help),
                                        style: TextStyle(
                                            decoration:
                                                TextDecoration.underline,
                                            color: Colors.white,
                                            fontSize: 12),
                                      )).marginOnly(top: 6)),
                            ]
                          : <Widget>[]))),
        ),
        if (closeButton != null && closeButton == true)
          Positioned(
            top: 18,
            right: 0,
            child: IconButton(
              icon: Icon(
                Icons.close,
                color: Colors.white,
                size: 20,
              ),
              onPressed: closeCard,
            ),
          ),
      ],
    );
  }

  @override
  void initState() {
    super.initState();
    _updateTimer = periodic_immediate(const Duration(seconds: 1), () async {
      await gFFI.serverModel.fetchID();
      final error = await bind.mainGetError();
      if (systemError != error) {
        systemError = error;
        setState(() {});
      }
      final v = await mainGetBoolOption(kOptionStopService);
      if (v != svcStopped.value) {
        svcStopped.value = v;
        setState(() {});
      }
      if (watchIsCanScreenRecording) {
        if (bind.mainIsCanScreenRecording(prompt: false)) {
          watchIsCanScreenRecording = false;
          setState(() {});
        }
      }
      if (watchIsProcessTrust) {
        if (bind.mainIsProcessTrusted(prompt: false)) {
          watchIsProcessTrust = false;
          setState(() {});
        }
      }
      if (watchIsInputMonitoring) {
        if (bind.mainIsCanInputMonitoring(prompt: false)) {
          watchIsInputMonitoring = false;
          // Do not notify for now.
          // Monitoring may not take effect until the process is restarted.
          // rustDeskWinManager.call(
          //     WindowType.RemoteDesktop, kWindowDisableGrabKeyboard, '');
          setState(() {});
        }
      }
      if (watchIsCanRecordAudio) {
        if (isMacOS) {
          Future.microtask(() async {
            if ((await osxCanRecordAudio() ==
                PermissionAuthorizeType.authorized)) {
              watchIsCanRecordAudio = false;
              setState(() {});
            }
          });
        } else {
          watchIsCanRecordAudio = false;
          setState(() {});
        }
      }
    });
    Get.put<RxBool>(svcStopped, tag: 'stop-service');
    rustDeskWinManager.registerActiveWindowListener(onActiveWindowChanged);

    screenToMap(window_size.Screen screen) => {
          'frame': {
            'l': screen.frame.left,
            't': screen.frame.top,
            'r': screen.frame.right,
            'b': screen.frame.bottom,
          },
          'visibleFrame': {
            'l': screen.visibleFrame.left,
            't': screen.visibleFrame.top,
            'r': screen.visibleFrame.right,
            'b': screen.visibleFrame.bottom,
          },
          'scaleFactor': screen.scaleFactor,
        };

    bool isChattyMethod(String methodName) {
      switch (methodName) {
        case kWindowBumpMouse: return true;
      }

      return false;
    }

    rustDeskWinManager.setMethodHandler((call, fromWindowId) async {
      if (!isChattyMethod(call.method)) {
        debugPrint("[Main] call ${call.method} from window $fromWindowId");
      }
      if (call.method == kWindowMainWindowOnTop) {
        windowOnTop(null);
      } else if (call.method == kWindowRefreshCurrentUser) {
        gFFI.userModel.refreshCurrentUser();
      } else if (call.method == kWindowGetScreenList) {
        return jsonEncode(
            (await window_size.getScreenList()).map(screenToMap).toList());
      } else if (call.method == kWindowActionRebuild) {
        reloadCurrentWindow();
      } else if (call.method == kWindowEventShow) {
        await rustDeskWinManager.registerActiveWindow(call.arguments["id"]);
      } else if (call.method == kWindowEventHide) {
        await rustDeskWinManager.unregisterActiveWindow(call.arguments['id']);
      } else if (call.method == kWindowConnect) {
        await connectMainDesktop(
          call.arguments['id'],
          isFileTransfer: call.arguments['isFileTransfer'],
          isViewCamera: call.arguments['isViewCamera'],
          isTerminal: call.arguments['isTerminal'],
          isTcpTunneling: call.arguments['isTcpTunneling'],
          isRDP: call.arguments['isRDP'],
          password: call.arguments['password'],
          forceRelay: call.arguments['forceRelay'],
          connToken: call.arguments['connToken'],
          loginMethod: call.arguments['loginMethod'] ?? '',
        );
      } else if (call.method == kWindowEventMcpControlTakenOver) {
        final args = call.arguments;
        if (args is Map &&
            args['session_id'] is String &&
            args['grant_id'] is String) {
          await McpServerManager.instance.onControlTakenOver(
              args['session_id'], args['grant_id']);
        } else {
          debugPrint(
              'Invalid MCP takeover arguments: expected session and grant IDs.');
        }
      } else if (call.method == kWindowBumpMouse) {
        return RdPlatformChannel.instance.bumpMouse(
          dx: call.arguments['dx'],
          dy: call.arguments['dy']);
      } else if (call.method == kWindowEventMoveTabToNewWindow) {
        final args = call.arguments.split(',');
        int? windowId;
        try {
          windowId = int.parse(args[0]);
        } catch (e) {
          debugPrint("Failed to parse window id '${call.arguments}': $e");
        }
        WindowType? windowType;
        try {
          windowType = WindowType.values.byName(args[3]);
        } catch (e) {
          debugPrint("Failed to parse window type '${call.arguments}': $e");
        }
        if (windowId != null && windowType != null) {
          await rustDeskWinManager.moveTabToNewWindow(
              windowId, args[1], args[2], windowType);
        }
      } else if (call.method == kWindowEventOpenMonitorSession) {
        final args = jsonDecode(call.arguments);
        final windowId = args['window_id'] as int;
        final peerId = args['peer_id'] as String;
        final display = args['display'] as int;
        final displayCount = args['display_count'] as int;
        final windowType = args['window_type'] as int;
        final screenRect = parseParamScreenRect(args);
        await rustDeskWinManager.openMonitorSession(
            windowId, peerId, display, displayCount, screenRect, windowType);
      } else if (call.method == kWindowEventRemoteWindowCoords) {
        final windowId = int.tryParse(call.arguments);
        if (windowId != null) {
          return jsonEncode(
              await rustDeskWinManager.getOtherRemoteWindowCoords(windowId));
        }
      }
    });
    _uniLinksSubscription = listenUniLinks();

    if (bind.isIncomingOnly()) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _updateWindowSize();
      });
    }
    // Pixel Desk: once per process, silently check for an update at
    // startup; a dialog appears only if a newer release exists.
    if (!_pixelUpdateChecked) {
      _pixelUpdateChecked = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _checkForUpdate(context, silent: true);
      });
      _updateTimer = Timer.periodic(const Duration(hours: 6), (_) {
        if (mounted) _checkForUpdate(context, silent: true);
      });
    }
    WidgetsBinding.instance.addObserver(this);
  }

  _updateWindowSize() {
    RenderObject? renderObject = _childKey.currentContext?.findRenderObject();
    if (renderObject == null) {
      return;
    }
    if (renderObject is RenderBox) {
      final size = renderObject.size;
      if (size != imcomingOnlyHomeSize) {
        imcomingOnlyHomeSize = size;
        windowManager.setSize(getIncomingOnlyHomeSize());
      }
    }
  }

  @override
  void dispose() {
    _uniLinksSubscription?.cancel();
    Get.delete<RxBool>(tag: 'stop-service');
    _updateTimer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    super.didChangeAppLifecycleState(state);
    if (state == AppLifecycleState.resumed) {
      shouldBeBlocked(_block, canBeBlocked);
    }
  }
}

void setPasswordDialog({VoidCallback? notEmptyCallback}) async {
  final p0 = TextEditingController(text: "");
  final p1 = TextEditingController(text: "");
  var errMsg0 = "";
  var errMsg1 = "";
  final localPasswordSet =
      (await bind.mainGetCommon(key: "local-permanent-password-set")) == "true";
  final permanentPasswordSet =
      (await bind.mainGetCommon(key: "permanent-password-set")) == "true";
  final presetPassword = permanentPasswordSet && !localPasswordSet;
  var canSubmit = false;
  final RxString rxPass = "".obs;
  final rules = [
    DigitValidationRule(),
    UppercaseValidationRule(),
    LowercaseValidationRule(),
    // SpecialCharacterValidationRule(),
    MinCharactersValidationRule(8),
  ];
  final maxLength = bind.mainMaxEncryptLen();
  final statusTip = localPasswordSet
      ? translate('password-hidden-tip')
      : (presetPassword ? translate('preset-password-in-use-tip') : '');
  final showStatusTipOnMobile =
      statusTip.isNotEmpty && !isDesktop && !isWebDesktop;

  gFFI.dialogManager.show((setState, close, context) {
    updateCanSubmit() {
      canSubmit = p0.text.trim().isNotEmpty || p1.text.trim().isNotEmpty;
    }

    submit() async {
      if (!canSubmit) {
        return;
      }
      setState(() {
        errMsg0 = "";
        errMsg1 = "";
      });
      final pass = p0.text.trim();
      if (pass.isNotEmpty) {
        final Iterable violations = rules.where((r) => !r.validate(pass));
        if (violations.isNotEmpty) {
          setState(() {
            errMsg0 =
                '${translate('Prompt')}: ${violations.map((r) => r.name).join(', ')}';
          });
          return;
        }
      }
      if (p1.text.trim() != pass) {
        setState(() {
          errMsg1 =
              '${translate('Prompt')}: ${translate("The confirmation is not identical.")}';
        });
        return;
      }
      final ok = await bind.mainSetPermanentPasswordWithResult(password: pass);
      if (!ok) {
        setState(() {
          errMsg0 = '${translate('Prompt')}: ${translate("Failed")}';
        });
        return;
      }
      if (pass.isNotEmpty) {
        notEmptyCallback?.call();
      }
      close();
    }

    return CustomAlertDialog(
      title: Row(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          Icon(Icons.key, color: MyTheme.accent),
          Text(translate("Set Password")).paddingOnly(left: 10),
        ],
      ),
      content: ConstrainedBox(
        constraints: const BoxConstraints(minWidth: 500),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              height: showStatusTipOnMobile ? 0.0 : 6.0,
            ),
            Row(
              children: [
                Expanded(
                  child: TextField(
                    obscureText: true,
                    decoration: InputDecoration(
                        labelText: translate('Password'),
                        errorText: errMsg0.isNotEmpty ? errMsg0 : null),
                    controller: p0,
                    autofocus: true,
                    onChanged: (value) {
                      rxPass.value = value.trim();
                      setState(() {
                        errMsg0 = '';
                        updateCanSubmit();
                      });
                    },
                    maxLength: maxLength,
                  ).workaroundFreezeLinuxMint(),
                ),
              ],
            ),
            Row(
              children: [
                Expanded(child: PasswordStrengthIndicator(password: rxPass)),
              ],
            ).marginOnly(top: 2, bottom: showStatusTipOnMobile ? 2 : 8),
            SizedBox(
              height: showStatusTipOnMobile ? 0.0 : 8.0,
            ),
            Row(
              children: [
                Expanded(
                  child: TextField(
                    obscureText: true,
                    decoration: InputDecoration(
                        labelText: translate('Confirmation'),
                        errorText: errMsg1.isNotEmpty ? errMsg1 : null),
                    controller: p1,
                    onChanged: (value) {
                      setState(() {
                        errMsg1 = '';
                        updateCanSubmit();
                      });
                    },
                    maxLength: maxLength,
                  ).workaroundFreezeLinuxMint(),
                ),
              ],
            ),
            if (statusTip.isNotEmpty)
              Row(
                children: [
                  Icon(Icons.info, color: Colors.amber, size: 18)
                      .marginOnly(right: 6),
                  Expanded(
                      child: Text(
                    statusTip,
                    style: const TextStyle(fontSize: 13, height: 1.1),
                  ))
                ],
              ).marginOnly(top: 6, bottom: 2),
            SizedBox(
              height: showStatusTipOnMobile ? 0.0 : 8.0,
            ),
            Obx(() => Wrap(
                  runSpacing: showStatusTipOnMobile ? 2.0 : 8.0,
                  spacing: 4,
                  children: rules.map((e) {
                    var checked = e.validate(rxPass.value.trim());
                    return Chip(
                        label: Text(
                          e.name,
                          style: TextStyle(
                              color: checked
                                  ? const Color(0xFF0A9471)
                                  : Color.fromARGB(255, 198, 86, 157)),
                        ),
                        backgroundColor: checked
                            ? const Color(0xFFD0F7ED)
                            : Color.fromARGB(255, 247, 205, 232));
                  }).toList(),
                ))
          ],
        ),
      ),
      actions: (() {
        final cancelButton = dialogButton(
          "Cancel",
          icon: Icon(Icons.close_rounded),
          onPressed: close,
          isOutline: true,
        );
        final removeButton = dialogButton(
          "Remove",
          icon: Icon(Icons.delete_outline_rounded),
          onPressed: () async {
            setState(() {
              errMsg0 = "";
              errMsg1 = "";
            });
            final ok =
                await bind.mainSetPermanentPasswordWithResult(password: "");
            if (!ok) {
              setState(() {
                errMsg0 = '${translate('Prompt')}: ${translate("Failed")}';
              });
              return;
            }
            close();
          },
          buttonStyle: ButtonStyle(
              backgroundColor: MaterialStatePropertyAll(Colors.red)),
        );
        final okButton = dialogButton(
          "OK",
          icon: Icon(Icons.done_rounded),
          onPressed: canSubmit ? submit : null,
        );
        if (!isDesktop && !isWebDesktop && localPasswordSet) {
          return [
            Align(
              alignment: Alignment.centerRight,
              child: FittedBox(
                fit: BoxFit.scaleDown,
                alignment: Alignment.centerRight,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    cancelButton,
                    const SizedBox(width: 4),
                    removeButton,
                    const SizedBox(width: 4),
                    okButton,
                  ],
                ),
              ),
            ),
          ];
        }
        return [
          cancelButton,
          if (localPasswordSet) removeButton,
          okButton,
        ];
      })(),
      onSubmit: canSubmit ? submit : null,
      onCancel: close,
    );
  });
}


// Collects the single Digest from a chunked hash conversion.
class _PixelDigestSink implements Sink<Digest> {
  Digest? value;
  @override
  void add(Digest data) => value = data;
  @override
  void close() {}
}
