// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class RecordsTest {
    private val record = PairingRecord("192.168.4.35:47811", ByteArray(32) { it.toByte() }, "Pixel", "phone-key-1")
    private val send = PendingSend("m-1", "fix the build é\n中", "instance-7", "s1")

    /** What the phone keeps of a pairing is what it reads back. */
    @Test
    fun a_pairing_reads_back_as_it_was_kept() {
        assertEquals(record, RecordCodec.decodePairing(RecordCodec.encode(record)))
    }

    /** A pairing with no label keeps none, and an empty label is not none. */
    @Test
    fun a_missing_label_and_an_empty_one_differ() {
        val none = PairingRecord("1.2.3.4:5", ByteArray(32), null, "k")
        val empty = PairingRecord("1.2.3.4:5", ByteArray(32), "", "k")
        assertNull(RecordCodec.decodePairing(RecordCodec.encode(none)).label)
        assertEquals("", RecordCodec.decodePairing(RecordCodec.encode(empty)).label)
    }

    /** Sends read back in order, with the text exactly as it was typed. */
    @Test
    fun sends_read_back_as_they_were_kept() {
        val sends = listOf(send, PendingSend("m-2", "", "i", "s2"))
        assertEquals(sends, RecordCodec.decodeSends(RecordCodec.encode(sends)))
        assertEquals(emptyList<PendingSend>(), RecordCodec.decodeSends(RecordCodec.encode(emptyList<PendingSend>())))
    }

    /** A record cut short, of another version, or followed by more bytes is refused, not read as far as it goes. */
    @Test
    fun a_record_that_is_not_whole_is_refused() {
        val whole = RecordCodec.encode(record)
        for (cut in 0 until whole.size) {
            assertThrows("cut at $cut", CorruptRecord::class.java) { RecordCodec.decodePairing(whole.copyOf(cut)) }
        }
        assertThrows(CorruptRecord::class.java) { RecordCodec.decodePairing(whole + 0) }
        assertThrows(CorruptRecord::class.java) { RecordCodec.decodePairing(byteArrayOf(2) + whole.copyOfRange(1, whole.size)) }
        val sends = RecordCodec.encode(listOf(send))
        for (cut in 0 until sends.size) {
            assertThrows("cut at $cut", CorruptRecord::class.java) { RecordCodec.decodeSends(sends.copyOf(cut)) }
        }
    }

    /** A length that says more than the record holds is refused without allocating it. */
    @Test
    fun a_length_larger_than_the_record_is_refused() {
        val huge = byteArrayOf(1, 0x7F, -1, -1, -1)
        assertThrows(CorruptRecord::class.java) { RecordCodec.decodePairing(huge) }
        assertThrows(CorruptRecord::class.java) { RecordCodec.decodeSends(huge) }
    }
}
