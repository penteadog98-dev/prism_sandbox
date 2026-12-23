-- Cells A/B: orientação, faces, vértices e complementaridade volumétrica.
--
-- A geometria-base pertence exclusivamente a faces.luau. Este módulo aplica
-- rotações próprias do cubo em torno do centro (8,8,8), sem redefinir gabaritos.

local Prism = require("./prism")
local Faces = require("./faces")

local Cells = {}

export type Cell = {
    kind: string,
    rotation: { id: number, matrix: Prism.Mat3 },
}

local function assertKind(kind: string)
    assert(kind == Prism.CellKind.A or kind == Prism.CellKind.B, "Cell desconhecida: " .. tostring(kind))
end

local function assertRotation(rotation: any)
    assert(type(rotation) == "table" and type(rotation.matrix) == "table", "rotação inválida")
    local matrix = rotation.matrix
    assert(Prism.matDet(matrix) == 1, "a rotação deve preservar orientação (determinante +1)")
    for i = 1, 3 do
        local rowCount = 0
        local columnCount = 0
        for j = 1, 3 do
            local a, b = matrix[i][j], matrix[j][i]
            assert(a == -1 or a == 0 or a == 1, "matriz de rotação inválida")
            assert(b == -1 or b == 0 or b == 1, "matriz de rotação inválida")
            if a ~= 0 then rowCount += 1 end
            if b ~= 0 then columnCount += 1 end
        end
        assert(rowCount == 1 and columnCount == 1, "matriz não é permutação com sinais")
    end
end

function Cells.new(kind: string, rotation: { id: number, matrix: Prism.Mat3 }): Cell
    assertKind(kind)
    assertRotation(rotation)
    return table.freeze({ kind = kind, rotation = rotation })
end

function Cells.complementKind(kind: string): string
    assertKind(kind)
    return if kind == Prism.CellKind.A then Prism.CellKind.B else Prism.CellKind.A
end

function Cells.complement(cell: Cell): Cell
    assertKind(cell.kind)
    assertRotation(cell.rotation)
    return Cells.new(Cells.complementKind(cell.kind), cell.rotation)
end

function Cells.faces(cell: Cell): { Faces.Face }
    assertKind(cell.kind)
    assertRotation(cell.rotation)
    local template = Faces.cellTemplate(cell.kind)
    local out = table.create(#template)
    for i, item in ipairs(template) do
        out[i] = Faces.rotate(item, cell.rotation)
    end
    return out
end

function Cells.vertices(cell: Cell): { Prism.Vec3 }
    return Faces.uniqueVertices(Cells.faces(cell))
end

function Cells.hypotenuse(cell: Cell): Faces.Face
    for _, item in ipairs(Cells.faces(cell)) do
        if item.kind == Prism.FaceKind.Hypotenuse then
            return item
        end
    end
    error("gabarito da Cell não contém hipotenusa")
end

function Cells.triangleAxis(cell: Cell): string
    for _, item in ipairs(Cells.faces(cell)) do
        if item.kind == Prism.FaceKind.Triangle then
            local axis = Prism.axisOf(item.normal)
            assert(axis ~= nil, "normal triangular não alinhada a um eixo")
            return axis
        end
    end
    error("gabarito da Cell não contém faces triangulares")
end

function Cells.volume(cell: Cell): number
    assertKind(cell.kind)
    assertRotation(cell.rotation)
    return Prism.BLOCK_VOLUME / 2
end

function Cells.validate(cell: Cell): (boolean, string?)
    local faces = Cells.faces(cell)
    if #faces ~= 5 then return false, "a Cell deve ter exatamente 5 faces" end
    if #Cells.vertices(cell) ~= 6 then return false, "a Cell deve ter exatamente 6 vértices" end

    local triangles, squares, hypotenuses = 0, 0, 0
    for _, item in ipairs(faces) do
        if item.kind == Prism.FaceKind.Triangle then
            triangles += 1
            if #item.vertices ~= 3 then return false, "face triangular com número incorreto de vértices" end
        elseif item.kind == Prism.FaceKind.Square then
            squares += 1
            if #item.vertices ~= 4 then return false, "face quadrada com número incorreto de vértices" end
        elseif item.kind == Prism.FaceKind.Hypotenuse then
            hypotenuses += 1
            if #item.vertices ~= 4 then return false, "hipotenusa deve ser quadrilateral" end
        else
            return false, "tipo de face desconhecido"
        end
    end
    if triangles ~= 2 or squares ~= 2 or hypotenuses ~= 1 then
        return false, "composição de faces inválida"
    end

    local h = Cells.hypotenuse(cell)
    if Prism.dot(h.normal, Prism.sub(Prism.CENTER_POINT, h.vertices[1])) ~= 0 then
        return false, "plano da hipotenusa não passa pelo centro do Block"
    end
    return true, nil
end

return Cells
