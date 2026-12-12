import sys
import zipfile
from xml.sax.saxutils import escape

ROWS = [
    ["Materia: 308 FÍSICA 103"],
    [],
    ["Horario", "Dias dictado", "Documento", "Nombre"],
    ["G1", "Lunes 8:00", "1.234.567-8", "PÉREZ GONZÁLEZ, MARÍA"],
    ["G1", "Lunes 8:00", 23456789, "RODRÍGUEZ, JUAN"],
    ["G2", "Martes 10:00", "3.456.789-0", "O'NEILL SILVA, ANA"],
    ["GX", "---", "4567890-1", "LÓPEZ  DA SILVA, PEDRO"],
    ["G2", "Martes 10:00", "5.678.901-2", "MARTÍNEZ, LUCÍA"],
    ["G2", "Martes 10:00", "5.678.901-2", "MARTÍNEZ,  LUCÍA"],
    ["G1", "Lunes 8:00", "", "SIN CÉDULA, ALGUIEN"],
    ["G1", "Lunes 8:00", "6.789.012-3", "ESTUDIANTE, DE PRUEBA"],
    ["G2", "Martes 10:00", "7.890.123-4", "DOCENTE, DE PRUEBA"],
    ["GRUPO  ÑANDÚ", "Jueves 14:00", "8.901.234-5", "SUÁREZ, CARLA"],
    ["G1", "Lunes 8:00", "9.012.345-6", "ROJAS, TOMÁS"],
    ["G2", "Martes 10:00", "9.012.345-6", "ROJAS, TOMÁS"],
    ["G2", "Martes 10:00", "7.890.123-4", "DOCENTE, DE PRUEBA"],
    [],
    ["Total inscriptos: 10"],
]


def cell(value):
    if isinstance(value, int):
        return f'<table:table-cell office:value-type="float" office:value="{value}"><text:p>{value}</text:p></table:table-cell>'
    return f'<table:table-cell office:value-type="string"><text:p>{escape(value)}</text:p></table:table-cell>'


def content():
    rows = "".join(f"<table:table-row>{''.join(cell(v) for v in row) or '<table:table-cell/>'}</table:table-row>" for row in ROWS)
    return (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" '
        'xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" '
        'xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2">'
        f'<office:body><office:spreadsheet><table:table table:name="Inscriptos">{rows}</table:table>'
        "</office:spreadsheet></office:body></office:document-content>"
    )


MANIFEST = (
    '<?xml version="1.0" encoding="UTF-8"?>'
    '<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">'
    '<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>'
    '<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>'
    "</manifest:manifest>"
)

with zipfile.ZipFile(sys.argv[1], "w") as ods:
    ods.writestr(zipfile.ZipInfo("mimetype"), "application/vnd.oasis.opendocument.spreadsheet", zipfile.ZIP_STORED)
    ods.writestr("META-INF/manifest.xml", MANIFEST, zipfile.ZIP_DEFLATED)
    ods.writestr("content.xml", content(), zipfile.ZIP_DEFLATED)
