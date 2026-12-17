// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The desktop's colour roles, resolved from Leo's tokens for light and dark. A role means the same
 * thing here as it does there: the window is `surfaceApp`, the conversation is a card of
 * `surfacePanel` on it, and status colours come only from the `status` roles.
 */
data class Roles(
    val surfaceApp: Color,
    val surfacePanel: Color,
    val surfaceSunken: Color,
    val surfaceSelected: Color,
    val borderHairline: Color,
    val borderSubtle: Color,
    val inkPrimary: Color,
    val inkSecondary: Color,
    val inkTertiary: Color,
    val inkDisabled: Color,
    val inkLink: Color,
    val accentFill: Color,
    val accentOn: Color,
    val errorInk: Color,
    val errorBg: Color,
    val successInk: Color,
    val successBg: Color,
    val warningInk: Color,
    val warningBg: Color,
    val infoInk: Color,
    val infoBg: Color,
)

val LightRoles = Roles(
    surfaceApp = Color(0xFFFAFAFB),
    surfacePanel = Color(0xFFFFFFFF),
    surfaceSunken = Color(0xFFF2F2F3),
    surfaceSelected = Color(0xFFEEF2FF),
    borderHairline = Color(0xFFF2F2F3),
    borderSubtle = Color(0xFFE4E4E5),
    inkPrimary = Color(0xFF1C1C1D),
    inkSecondary = Color(0xFF464649),
    inkTertiary = Color(0xFF78787C),
    inkDisabled = Color(0x801C1C1D),
    inkLink = Color(0xFF434FCF),
    accentFill = Color(0xFF434FCF),
    accentOn = Color(0xFFFFFFFF),
    errorInk = Color(0xFFB4020E),
    errorBg = Color(0xFFFFEDEB),
    successInk = Color(0xFF1C713D),
    successBg = Color(0xFFE8F6EC),
    warningInk = Color(0xFF745C00),
    warningBg = Color(0xFFFCF2D4),
    infoInk = Color(0xFF0154CC),
    infoBg = Color(0xFFE9F3FF),
)

val DarkRoles = Roles(
    surfaceApp = Color(0xFF141415),
    surfacePanel = Color(0xFF1C1C1D),
    surfaceSunken = Color(0xFF252527),
    surfaceSelected = Color(0xFF1A1F38),
    borderHairline = Color(0xFF303032),
    borderSubtle = Color(0xFF303032),
    inkPrimary = Color(0xFFE4E4E5),
    inkSecondary = Color(0xFFC9C9CA),
    inkTertiary = Color(0xFF909093),
    inkDisabled = Color(0x80E4E4E5),
    inkLink = Color(0xFFBCC6F3),
    accentFill = Color(0xFFBCC6F3),
    accentOn = Color(0xFF212848),
    errorInk = Color(0xFFFF7F72),
    errorBg = Color(0xFF391816),
    successInk = Color(0xFF38C971),
    successBg = Color(0xFF0A2716),
    warningInk = Color(0xFFCFA608),
    warningBg = Color(0xFF2C2000),
    infoInk = Color(0xFF78ABFF),
    infoBg = Color(0xFF112238),
)

val LocalRoles = staticCompositionLocalOf { LightRoles }

/** The desktop's type roles: size and line height in sp, from Leo's fonts. */
object Type {
    val large = TextStyle(fontSize = 16.sp, lineHeight = 24.sp)
    val body = TextStyle(fontSize = 14.sp, lineHeight = 22.sp)
    val bodyStrong = body.copy(fontWeight = FontWeight.SemiBold)
    val meta = TextStyle(fontSize = 12.sp, lineHeight = 18.sp)
    val metaStrong = meta.copy(fontWeight = FontWeight.SemiBold)
    val caption = TextStyle(fontSize = 11.sp, lineHeight = 16.sp)
    val heading = TextStyle(fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold)
    val code = TextStyle(fontSize = 12.sp, lineHeight = 14.4.sp, fontFamily = FontFamily.Monospace)
}

/** The desktop's radius and spacing roles, in dp. */
object Space {
    val chip = 4.dp
    val control = 8.dp
    val card = 12.dp
    val field = 16.dp
    val bubble = 24.dp
    val s = 4.dp
    val m = 8.dp
    val l = 12.dp
    val xl = 16.dp
    val xxl = 24.dp
}

@Composable
fun BraveTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    val roles = if (dark) DarkRoles else LightRoles
    val scheme = if (dark) {
        darkColorScheme(
            primary = roles.accentFill,
            onPrimary = roles.accentOn,
            background = roles.surfaceApp,
            onBackground = roles.inkPrimary,
            surface = roles.surfacePanel,
            onSurface = roles.inkPrimary,
            error = roles.errorInk,
        )
    } else {
        lightColorScheme(
            primary = roles.accentFill,
            onPrimary = roles.accentOn,
            background = roles.surfaceApp,
            onBackground = roles.inkPrimary,
            surface = roles.surfacePanel,
            onSurface = roles.inkPrimary,
            error = roles.errorInk,
        )
    }
    CompositionLocalProvider(LocalRoles provides roles) {
        MaterialTheme(colorScheme = scheme, content = content)
    }
}
