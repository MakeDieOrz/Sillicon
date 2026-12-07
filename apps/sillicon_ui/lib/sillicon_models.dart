/// Flutter / Dart FRB v2 layout & posture contract for `apps/sillicon_ui`.
///
/// Enforces Hard Redline #4: Never inspect `userInterfaceIdiom` to gate
/// desktop-class multi-pane or dual-slot layouts (iPhone Duo unfolded reports `.phone`).

enum SilliconSizeClass { compact, regular }

enum SilliconFoldablePosture {
  flatUnfolded,
  outerCoverCompact,
  halfFoldedHover,
}

class SilliconViewportMetrics {
  const SilliconViewportMetrics({
    required this.widthPt,
    required this.heightPt,
    required this.scaleFactor,
    required this.horizontalSizeClass,
    required this.verticalSizeClass,
    required this.posture,
    this.hingeAngleDeg,
    this.hingeReservedTopPt,
    this.hingeReservedHeightPt,
    this.remoteAppMinWidthPt,
  });

  final double widthPt;
  final double heightPt;
  final double scaleFactor;
  final SilliconSizeClass horizontalSizeClass;
  final SilliconSizeClass verticalSizeClass;
  final SilliconFoldablePosture posture;
  final double? hingeAngleDeg;
  final double? hingeReservedTopPt;
  final double? hingeReservedHeightPt;
  final double? remoteAppMinWidthPt;

  bool get isLaptopClamshellSplit =>
      posture == SilliconFoldablePosture.halfFoldedHover &&
      hingeAngleDeg != null &&
      hingeAngleDeg! >= 90.0 &&
      hingeAngleDeg! <= 130.0;

  bool get isRegularDesktopCanvas =>
      !isLaptopClamshellSplit &&
      posture != SilliconFoldablePosture.outerCoverCompact &&
      horizontalSizeClass == SilliconSizeClass.regular &&
      verticalSizeClass == SilliconSizeClass.regular;
}
