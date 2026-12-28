// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import java.math.BigInteger
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class KeysTest {
    /** A release build accepts a key only where the platform says hardware holds it. */
    @Test
    fun the_hardware_only_policy_refuses_a_key_held_in_software() {
        assertTrue(KeyPolicy.HARDWARE_ONLY.admits(KeyHolding.StrongBox))
        assertTrue(KeyPolicy.HARDWARE_ONLY.admits(KeyHolding.TrustedEnvironment))
        assertFalse(KeyPolicy.HARDWARE_ONLY.admits(KeyHolding.Software))
    }

    /** The policy a debug build on an emulator asks for admits the same hardware keys and a software one. */
    @Test
    fun the_policy_that_allows_software_admits_every_holding() {
        for (holding in KeyHolding.entries) {
            assertTrue(KeyPolicy.allowingSoftware().admits(holding))
        }
    }

    /** The point is 0x04 and two 32-byte coordinates, so a coordinate that starts with a zero byte keeps its width. */
    @Test
    fun a_point_pads_a_short_coordinate_to_32_bytes() {
        val point = PublicPoint.of(BigInteger.ONE, BigInteger.TWO)
        assertEquals(PublicPoint.SIZE, point.size)
        assertEquals(0x04, point[0].toInt())
        assertEquals(1, point[32].toInt())
        assertEquals(2, point[64].toInt())
        assertTrue(point.slice(1..31).all { it == 0.toByte() })
    }

    /** A coordinate whose top bit is set is written with a sign byte by BigInteger, which the point does not keep. */
    @Test
    fun a_point_drops_the_sign_byte_of_a_large_coordinate() {
        val big = BigInteger(1, ByteArray(32) { 0xFF.toByte() })
        val point = PublicPoint.of(big, big)
        assertEquals(PublicPoint.SIZE, point.size)
        assertArrayEquals(ByteArray(32) { 0xFF.toByte() }, point.copyOfRange(1, 33))
        assertArrayEquals(ByteArray(32) { 0xFF.toByte() }, point.copyOfRange(33, 65))
    }

    /** A value too large for a P-256 coordinate, or a negative one, is not a point. */
    @Test
    fun a_point_refuses_a_coordinate_that_is_not_one() {
        assertThrows(IllegalArgumentException::class.java) { PublicPoint.of(BigInteger.ONE.shiftLeft(256), BigInteger.ONE) }
        assertThrows(IllegalArgumentException::class.java) { PublicPoint.of(BigInteger.ONE.negate(), BigInteger.ONE) }
    }
}
